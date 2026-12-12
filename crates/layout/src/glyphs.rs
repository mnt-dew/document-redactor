//! Глифы абзаца для вывода готовой раскладки (PDF, S0-24; IO-8, RISK-1; ADR-0001 п. 2).
//!
//! Раскладка ([`crate::layout`]) отдаёт строки (`LineBox`) без глифов. Чтобы нарисовать строку
//! тем же набором глифов, которым её измерило ядро, вывод (PDF) получает глифы абзаца отсюда:
//! тот же `Shaper` с теми же отключёнными возможностями OpenType, тот же порядок фрагментов
//! и те же правила нулевой ширины (мягкий перенос, принудительные разрывы). Сумма advance
//! width глифов строки совпадает с шириной, по которой ядро переносило строки.

use crate::LayoutError;
use crate::engine::{SHY, is_forced_break};
use crate::fonts::{FaceId, FontSet};
use crate::shaping::Shaper;
use crate::types::ParagraphInput;

/// Начертание и кегль отрезка текста.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphStyle {
    pub face: FaceId,
    /// Кегль в полупунктах (28 = 14 пт).
    pub size_half_pt: u16,
    pub units_per_em: u16,
}

/// Глиф абзаца.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapedGlyph {
    /// Номер глифа в файле шрифта начертания `style`.
    pub glyph_id: u16,
    /// Индекс в [`ParagraphGlyphs::styles`]. Глифы подряд с одним индексом — отрезок, ширину
    /// которого ядро переводит в EMU одним делением (ADR-0001 п. 3).
    pub style: u16,
    /// Кластер: начало и конец (не включая) в тексте абзаца, байты UTF-8.
    pub cluster_byte: u32,
    pub cluster_end_byte: u32,
    /// Начало кластера в тексте абзаца, UTF-16 code units (как `LineBox::start`).
    pub cluster_utf16: u32,
    /// Первый глиф кластера (ему принадлежит текст кластера).
    pub first_in_cluster: bool,
    /// Первый символ кластера.
    pub ch: char,
    /// Advance width, единицы шрифта. У мягкого переноса и принудительных разрывов — 0, как
    /// при переносе строк.
    pub advance_units: i32,
}

/// Глифы абзаца: склеенный текст фрагментов, стили и глифы в порядке текста.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParagraphGlyphs {
    pub text: String,
    pub styles: Vec<GlyphStyle>,
    pub glyphs: Vec<ShapedGlyph>,
}

impl ParagraphGlyphs {
    /// Текст кластера глифа.
    pub fn cluster_text(&self, g: &ShapedGlyph) -> &str {
        self.text
            .get(g.cluster_byte as usize..g.cluster_end_byte as usize)
            .unwrap_or("")
    }
}

/// Глифы абзаца — тем же shaping, что и при раскладке.
pub fn paragraph_glyphs(
    fonts: &FontSet,
    p: &ParagraphInput,
) -> Result<ParagraphGlyphs, LayoutError> {
    let mut shaper = Shaper::new(fonts);
    let mut text = String::new();
    let mut styles: Vec<GlyphStyle> = Vec::new();
    let mut glyphs = Vec::new();
    let mut raw = Vec::new();
    for run in &p.runs {
        let face = fonts.resolve(&run.font_family, run.bold, run.italic).face;
        let units_per_em = fonts
            .metrics(face)
            .ok_or_else(|| LayoutError::Font("нет начертания".to_owned()))?
            .units_per_em;
        let style = GlyphStyle {
            face,
            size_half_pt: run.size_half_pt,
            units_per_em,
        };
        // Одинаковые начертание и кегль — один стиль, как `StyleKey` при раскладке.
        let idx = match styles.iter().position(|s| *s == style) {
            Some(i) => i,
            None => {
                styles.push(style);
                styles.len() - 1
            }
        };
        let idx = u16::try_from(idx).map_err(|_| {
            LayoutError::InvalidArgument("слишком много стилей в абзаце".to_owned())
        })?;
        let base = u32::try_from(text.len())
            .map_err(|_| LayoutError::InvalidArgument("слишком длинный абзац".to_owned()))?;
        raw.clear();
        shaper.shape_glyphs(face, &run.text, &mut raw)?;
        // Границы кластеров фрагмента по возрастанию (направление письма — слева направо).
        let mut starts: Vec<u32> = raw.iter().map(|g| g.0).collect();
        starts.sort_unstable();
        starts.dedup();
        let run_len = u32::try_from(run.text.len())
            .map_err(|_| LayoutError::InvalidArgument("слишком длинный абзац".to_owned()))?;
        let mut prev_cluster = None;
        for &(cluster, glyph_id, advance) in &raw {
            let end = match starts.binary_search(&cluster) {
                Ok(i) => starts.get(i + 1).copied().unwrap_or(run_len),
                Err(_) => run_len,
            };
            let ch = run
                .text
                .get(cluster as usize..)
                .and_then(|s| s.chars().next())
                .ok_or_else(|| LayoutError::Internal("кластер вне текста".to_owned()))?;
            let zero = is_forced_break(ch) || ch == SHY;
            let off = |v: u32| {
                base.checked_add(v)
                    .ok_or_else(|| LayoutError::Internal("переполнение смещения".to_owned()))
            };
            glyphs.push(ShapedGlyph {
                glyph_id,
                style: idx,
                cluster_byte: off(cluster)?,
                cluster_end_byte: off(end)?,
                cluster_utf16: 0,
                first_in_cluster: prev_cluster != Some(cluster),
                ch,
                advance_units: if zero { 0 } else { advance },
            });
            prev_cluster = Some(cluster);
        }
        text.push_str(&run.text);
    }
    // Смещения UTF-16 по байтовым смещениям кластеров (они растут по порядку глифов).
    let mut utf16 = 0u32;
    let mut byte = 0usize;
    let mut chars = text.char_indices().peekable();
    for g in &mut glyphs {
        let target = g.cluster_byte as usize;
        if target < byte {
            return Err(LayoutError::Internal("кластеры не по порядку".to_owned()));
        }
        while let Some(&(b, c)) = chars.peek() {
            if b >= target {
                break;
            }
            utf16 += c.len_utf16() as u32;
            chars.next();
        }
        byte = target;
        g.cluster_utf16 = utf16;
    }
    Ok(ParagraphGlyphs {
        text,
        styles,
        glyphs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::font_set;
    use crate::types::{Align, RunInput};

    fn para(runs: Vec<RunInput>) -> ParagraphInput {
        ParagraphInput {
            id: "p".to_owned(),
            runs,
            align: Align::Left,
            first_line_indent_emu: 0,
            line_spacing240: 240,
            space_before_emu: 0,
            space_after_emu: 0,
        }
    }

    fn run(text: &str, bold: bool) -> RunInput {
        RunInput {
            text: text.to_owned(),
            font_family: "Times New Roman".to_owned(),
            size_half_pt: 28,
            bold,
            italic: false,
        }
    }

    #[test]
    fn glyphs_follow_text_and_styles() {
        let fonts = font_set().unwrap();
        let p = para(vec![run("Абв ", false), run("𝔸г\u{00AD}д", true)]);
        let g = paragraph_glyphs(fonts, &p).unwrap();
        assert_eq!(g.text, "Абв 𝔸г\u{00AD}д");
        assert_eq!(g.styles.len(), 2);
        assert_ne!(g.styles[0].face, g.styles[1].face);
        let starts: Vec<u32> = g.glyphs.iter().map(|x| x.cluster_utf16).collect();
        // «𝔸» — два code unit UTF-16.
        assert_eq!(starts, vec![0, 1, 2, 3, 4, 6, 7, 8]);
        let texts: Vec<&str> = g.glyphs.iter().map(|x| g.cluster_text(x)).collect();
        assert_eq!(texts, vec!["А", "б", "в", " ", "𝔸", "г", "\u{00AD}", "д"]);
        // Мягкий перенос — нулевой ширины, как при переносе строк.
        assert_eq!(g.glyphs[6].advance_units, 0);
        assert!(g.glyphs.iter().all(|x| x.first_in_cluster));
        // Ширина совпадает с измерением раскладки.
        let m = crate::measure(fonts, "Абв ", "Times New Roman", 28, false, false).unwrap();
        let sum: i64 = g.glyphs[..4]
            .iter()
            .map(|x| i64::from(x.advance_units))
            .sum();
        assert_eq!(sum, m.total_units);
    }
}
