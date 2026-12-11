//! Общие помощники тестов раскладки.
#![allow(dead_code)]

use std::fmt::Write as _;

use rdk_layout::{LayoutRequest, LayoutResult, ParagraphInput};
use sha2::{Digest, Sha256};

/// Текст абзаца (склейка фрагментов).
pub fn paragraph_text(p: &ParagraphInput) -> String {
    p.runs.iter().map(|r| r.text.as_str()).collect()
}

/// Подстрока по смещениям UTF-16.
pub fn slice_utf16(text: &str, start: u32, end: u32) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let s = units.get(start as usize..end as usize).unwrap_or(&[]);
    String::from_utf16_lossy(s)
}

/// Видимое представление служебных символов в снимках.
pub fn visible(s: &str) -> String {
    s.replace('\u{00A0}', "·")
        .replace('\u{00AD}', "~")
        .replace('\n', "⏎")
}

/// Подробный текстовый снимок раскладки (без времени выполнения).
pub fn render(req: &LayoutRequest, res: &LayoutResult) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "fontSetHash: {}", res.font_set_hash);
    for page in &res.pages {
        let _ = writeln!(
            out,
            "== страница {} ({} строк)",
            page.index + 1,
            page.lines.len()
        );
        for l in &page.lines {
            let p = req.paragraphs.iter().find(|p| p.id == l.paragraph_id);
            let text = p.map(paragraph_text).unwrap_or_default();
            let short = l.paragraph_id.rsplit('-').next().unwrap_or("");
            let _ = writeln!(
                out,
                "{short} [{}..{}) x={} base={} w={} h={} extra={} |{}|",
                l.start,
                l.end,
                l.x_emu,
                l.baseline_emu,
                l.width_emu,
                l.height_emu,
                l.extra_word_spacing_emu,
                visible(&slice_utf16(&text, l.start, l.end))
            );
        }
    }
    out
}

/// Сводка по страницам и SHA-256 всей геометрии (для больших документов).
pub fn summary(res: &LayoutResult) -> String {
    let mut out = String::new();
    let json = serde_json::to_vec(&res.pages).unwrap_or_default();
    let hash: String = Sha256::digest(&json)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let lines: usize = res.pages.iter().map(|p| p.lines.len()).sum();
    let _ = writeln!(out, "fontSetHash: {}", res.font_set_hash);
    let _ = writeln!(out, "страниц: {}, строк: {lines}", res.pages.len());
    let _ = writeln!(out, "sha256(pages): {hash}");
    for page in &res.pages {
        let first = page.lines.first();
        let last = page.lines.last();
        let id = |l: Option<&rdk_layout::LineBox>| {
            l.map(|l| {
                format!(
                    "{}@{}",
                    l.paragraph_id.rsplit('-').next().unwrap_or(""),
                    l.start
                )
            })
            .unwrap_or_default()
        };
        let _ = writeln!(
            out,
            "стр. {:>3}: строк {:>2}, с {} по {}, низ {}",
            page.index + 1,
            page.lines.len(),
            id(first),
            id(last),
            last.map_or(0, |l| l.baseline_emu)
        );
    }
    out
}
