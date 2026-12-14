//! Экспорт готовой раскладки в PDF (S0-24; RISK-1, IO-8; ADR-0001, вариант C).
//!
//! Правила (никакой собственной раскладки — всё из `LayoutResult` и глифов ядра):
//! - страница — `PageLayout`, размер листа — `PageGeometry` (1 пт = 12 700 EMU);
//! - строка рисуется глифами [`rdk_layout::paragraph_glyphs`] из диапазона
//!   `[start, bodyEnd)`; начало строки — `xEmu`, базовая линия — `baselineEmu`;
//! - внутри строки глифы одного стиля подряд образуют отрезок; начало каждого отрезка — целые
//!   EMU, как при подсчёте ширины ядром (ширина отрезка переводится в EMU одним делением
//!   с округлением вниз, ADR-0001 п. 3), положение глифов внутри отрезка — по их advance width;
//! - добавка `extraWordSpacingEmu` (выравнивание по ширине) — после каждого пробела U+0020
//!   строки (сдвигом в операторе TJ: в шрифтах Type0 оператор Tw не действует);
//! - при `hyphen` в конце строки рисуется дефис «-» стилем мягкого переноса;
//! - не рисуются символы по правилу [`is_invisible`] (мягкий перенос, разрывы, управляющие);
//!   их ширина при переносе строк учитывается сдвигом.
//!
//! Файл детерминирован: нет дат, идентификатора файла и случайных значений; порядок объектов
//! и шрифтов — по порядку страниц и строк.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use pdf_writer::{Content, Name, Pdf, Rect, Ref, Str, TextStr};
use rdk_layout::{
    FontSet, LineBox, PageGeometry, PageLayout, ParagraphGlyphs, ParagraphInput, font_set,
    paragraph_glyphs,
};

use crate::PdfError;
use crate::fonts::FontRegistry;

/// 1 пт = 12 700 EMU.
const EMU_PER_PT: f64 = 12_700.0;
/// 1 полупункт = 6 350 EMU.
const EMU_PER_HALF_PT: i64 = 6_350;

fn pt(emu: f64) -> f32 {
    (emu / EMU_PER_PT) as f32
}

/// Символ не рисуется в PDF — единственное место этого правила (тест K7 ссылается сюда).
///
/// Не рисуются: мягкий перенос U+00AD (дефис появляется только при разрыве строки на нём,
/// `LineBox::hyphen`), разрывы строки U+2028/U+2029 и все управляющие символы Unicode
/// (`\n`, `\r`, табуляция и т.п.). Их ширина по раскладке сохраняется сдвигом в TJ, а в текст
/// для ToUnicode они не попадают (из текста кластера тоже удаляются).
pub fn is_invisible(c: char) -> bool {
    c.is_control() || matches!(c, '\u{00AD}' | '\u{2028}' | '\u{2029}')
}

/// Часть массива оператора TJ.
#[derive(Debug, PartialEq)]
enum TjPart {
    Codes(Vec<u8>),
    /// Сдвиг в тысячных долях кегля (положительный — влево, как в TJ).
    Adjust(f64),
}

/// Отрезок строки одним стилем.
#[derive(Debug)]
struct Segment {
    face: usize,
    size_half_pt: u16,
    x_emu: i64,
    parts: Vec<TjPart>,
}

impl Segment {
    fn push_code(&mut self, cid: u16) {
        if let Some(TjPart::Codes(c)) = self.parts.last_mut() {
            c.extend_from_slice(&cid.to_be_bytes());
        } else {
            self.parts.push(TjPart::Codes(cid.to_be_bytes().to_vec()));
        }
    }

    fn push_adjust(&mut self, v: f64) {
        if v.abs() < 1e-9 {
            return;
        }
        if let Some(TjPart::Adjust(a)) = self.parts.last_mut() {
            *a += v;
        } else {
            self.parts.push(TjPart::Adjust(v));
        }
    }

    fn has_codes(&self) -> bool {
        self.parts.iter().any(|p| matches!(p, TjPart::Codes(_)))
    }
}

/// Глиф строки для вывода.
struct DrawGlyph<'a> {
    style: u16,
    gid: u16,
    /// Текст для ToUnicode (пустой у второго и следующих глифов кластера); `None` — глиф не
    /// рисуется, только сдвиг на `advance`.
    text: Option<Cow<'a, str>>,
    /// Advance width по раскладке, единицы шрифта.
    advance: i32,
    /// Пробел U+0020: после него добавка выравнивания по ширине.
    space: bool,
}

/// Глифы строки `[start, bodyEnd)` и дефис мягкого переноса.
fn line_glyphs<'p>(
    fonts: &FontSet,
    registry: &mut FontRegistry,
    pg: &'p ParagraphGlyphs,
    line: &LineBox,
) -> Result<Vec<DrawGlyph<'p>>, PdfError> {
    let mut out = Vec::new();
    for g in &pg.glyphs {
        if g.cluster_utf16 < line.start || g.cluster_utf16 >= line.body_end {
            continue;
        }
        let text = if is_invisible(g.ch) {
            None
        } else if g.first_in_cluster {
            // Копия текста — только если в кластере есть невидимые символы.
            let t = pg.cluster_text(g);
            Some(if t.chars().any(is_invisible) {
                Cow::Owned(t.chars().filter(|c| !is_invisible(*c)).collect())
            } else {
                Cow::Borrowed(t)
            })
        } else {
            Some(Cow::Borrowed(""))
        };
        out.push(DrawGlyph {
            style: g.style,
            gid: g.glyph_id,
            text,
            advance: g.advance_units,
            space: g.ch == ' ' && g.first_in_cluster,
        });
    }
    if line.hyphen {
        // Стиль мягкого переноса — последнего символа видимой части строки.
        let style = out
            .last()
            .map(|d| d.style)
            .ok_or(PdfError::Mismatch("дефис в пустой строке"))?;
        let st = pg
            .styles
            .get(usize::from(style))
            .ok_or(PdfError::Mismatch("нет стиля абзаца"))?;
        let face = registry.index(fonts, st.face)?;
        let f = registry
            .get(face)
            .ok_or_else(|| PdfError::Font("нет шрифта".to_owned()))?;
        if let Some(gid) = f.glyph_of('-') {
            out.push(DrawGlyph {
                style,
                gid,
                text: Some(Cow::Borrowed("-")),
                advance: f.hmtx_advance(gid),
                space: false,
            });
        }
    }
    Ok(out)
}

/// Отрезки строки (см. правила модуля). Пустой список — рисовать нечего.
fn line_segments(
    fonts: &FontSet,
    registry: &mut FontRegistry,
    pg: &ParagraphGlyphs,
    line: &LineBox,
) -> Result<Vec<Segment>, PdfError> {
    let glyphs = line_glyphs(fonts, registry, pg, line)?;
    let extra = i64::from(line.extra_word_spacing_emu);
    let mut segments: Vec<Segment> = Vec::new();
    // Ширина закрытых отрезков (EMU, с добавками за пробелы) и открытый отрезок:
    // (стиль, сумма advance в единицах шрифта).
    let mut closed: i64 = 0;
    let mut open: Option<(u16, i64)> = None;
    let mut size_emu: i64 = 1;
    let mut upm: i64 = 1;
    for d in &glyphs {
        if open.map(|o| o.0) != Some(d.style) {
            if let Some((_, units)) = open {
                closed += (units * size_emu).div_euclid(upm);
            }
            let st = pg
                .styles
                .get(usize::from(d.style))
                .ok_or(PdfError::Mismatch("нет стиля абзаца"))?;
            size_emu = i64::from(st.size_half_pt) * EMU_PER_HALF_PT;
            upm = i64::from(st.units_per_em.max(1));
            segments.push(Segment {
                face: registry.index(fonts, st.face)?,
                size_half_pt: st.size_half_pt,
                x_emu: i64::from(line.x_emu) + closed,
                parts: Vec::new(),
            });
            open = Some((d.style, 0));
        }
        if let Some(o) = open.as_mut() {
            o.1 += i64::from(d.advance);
        }
        let seg = segments
            .last_mut()
            .ok_or_else(|| PdfError::Font("нет отрезка".to_owned()))?;
        let f = registry
            .get_mut(seg.face)
            .ok_or_else(|| PdfError::Font("нет шрифта".to_owned()))?;
        // Сдвиг TJ в тысячных долях кегля: −(advance раскладки − ширина W) · 1000 / upm.
        let k = 1000.0 / upm as f64;
        match &d.text {
            Some(text) => {
                let cid = f.cid(d.gid, text)?;
                seg.push_code(cid);
                let w = f.hmtx_advance(d.gid);
                seg.push_adjust(-f64::from(d.advance - w) * k);
            }
            None => seg.push_adjust(-f64::from(d.advance) * k),
        }
        if d.space && extra != 0 {
            seg.push_adjust(-(extra as f64) * 1000.0 / size_emu as f64);
            closed += extra;
        }
    }
    segments.retain(Segment::has_codes);
    Ok(segments)
}

/// Пишет строку в поток содержимого страницы.
fn draw_line(
    content: &mut Content,
    registry: &FontRegistry,
    segments: &[Segment],
    baseline_y: f32,
) -> Result<(), PdfError> {
    content.begin_text();
    for seg in segments {
        let f = registry
            .get(seg.face)
            .ok_or_else(|| PdfError::Font("нет шрифта".to_owned()))?;
        content.set_font(
            Name(f.resource.as_bytes()),
            f32::from(seg.size_half_pt) / 2.0,
        );
        content.set_text_matrix([1.0, 0.0, 0.0, 1.0, pt(seg.x_emu as f64), baseline_y]);
        let mut show = content.show_positioned();
        let mut items = show.items();
        for part in &seg.parts {
            match part {
                TjPart::Codes(c) => {
                    items.show(Str(c));
                }
                TjPart::Adjust(a) => {
                    items.adjust(*a as f32);
                }
            }
        }
    }
    content.end_text();
    Ok(())
}

/// Экспортирует раскладку в PDF (S0-24, IO-8). `paragraphs` — абзацы документа, по которым
/// построена раскладка `pages` с геометрией `geometry` (порядок не важен, строки ссылаются
/// на абзацы по `id`). Возвращает байты файла PDF 1.7.
pub fn export_pdf<'a>(
    geometry: &PageGeometry,
    paragraphs: impl IntoIterator<Item = &'a ParagraphInput>,
    pages: &[PageLayout],
) -> Result<Vec<u8>, PdfError> {
    let fonts = font_set()?;
    let by_id: HashMap<&str, &ParagraphInput> =
        paragraphs.into_iter().map(|p| (p.id.as_str(), p)).collect();
    let mut shaped: HashMap<&str, ParagraphGlyphs> = HashMap::new();
    let mut registry = FontRegistry::default();
    let page_h = f64::from(geometry.height_emu);

    // Содержимое страниц и шрифты каждой страницы.
    let mut contents: Vec<(Vec<u8>, BTreeSet<usize>)> = Vec::with_capacity(pages.len());
    for page in pages {
        let mut content = Content::new();
        let mut used = BTreeSet::new();
        for line in &page.lines {
            if line.start >= line.body_end && !line.hyphen {
                continue;
            }
            let id = line.paragraph_id.as_str();
            if !shaped.contains_key(id) {
                let p = by_id
                    .get(id)
                    .ok_or(PdfError::Mismatch("строка ссылается на неизвестный абзац"))?;
                shaped.insert(id, paragraph_glyphs(fonts, p)?);
            }
            let pg = shaped
                .get(id)
                .ok_or(PdfError::Mismatch("строка ссылается на неизвестный абзац"))?;
            let segments = line_segments(fonts, &mut registry, pg, line)?;
            if segments.is_empty() {
                continue;
            }
            used.extend(segments.iter().map(|s| s.face));
            let y = pt(page_h - f64::from(line.baseline_emu));
            draw_line(&mut content, &registry, &segments, y)?;
        }
        contents.push((content.finish().into_vec(), used));
    }

    // Объекты: 1 — каталог, 2 — дерево страниц, 3 — сведения о документе, далее страницы
    // (страница, содержимое), затем шрифты.
    let mut next = 1;
    let mut alloc = || {
        let r = Ref::new(next);
        next += 1;
        r
    };
    let catalog = alloc();
    let tree = alloc();
    let info = alloc();
    let page_refs: Vec<(Ref, Ref)> = contents.iter().map(|_| (alloc(), alloc())).collect();
    let font_refs: Vec<Ref> = (0..registry.len()).map(|_| alloc()).collect();

    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    let count =
        i32::try_from(pages.len()).map_err(|_| PdfError::Mismatch("слишком много страниц"))?;
    pdf.pages(tree)
        .kids(page_refs.iter().map(|(p, _)| *p))
        .count(count);
    pdf.document_info(info).producer(TextStr(concat!(
        "Редакция, rdk-io-pdf ",
        env!("CARGO_PKG_VERSION")
    )));

    let media = Rect::new(
        0.0,
        0.0,
        pt(f64::from(geometry.width_emu)),
        pt(f64::from(geometry.height_emu)),
    );
    for ((page_ref, content_ref), (data, used)) in page_refs.iter().zip(&contents) {
        let mut page = pdf.page(*page_ref);
        page.media_box(media).parent(tree).contents(*content_ref);
        let mut resources = page.resources();
        let mut dict = resources.fonts();
        for &i in used {
            let (Some(f), Some(r)) = (registry.get(i), font_refs.get(i)) else {
                return Err(PdfError::Font("нет шрифта".to_owned()));
            };
            dict.pair(Name(f.resource.as_bytes()), *r);
        }
        drop(dict);
        drop(resources);
        drop(page);
        pdf.stream(*content_ref, data);
    }
    registry.write(
        &mut pdf,
        |i| font_refs.get(i).copied().unwrap_or(Ref::new(1)),
        alloc,
    )?;
    Ok(pdf.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdk_layout::{Align, LayoutRequest, RunInput, layout};

    fn para(id: &str, text: &str, align: Align) -> ParagraphInput {
        ParagraphInput {
            id: id.to_owned(),
            runs: vec![RunInput {
                text: text.to_owned(),
                font_family: "Times New Roman".to_owned(),
                size_half_pt: 28,
                bold: false,
                italic: false,
            }],
            align,
            first_line_indent_emu: 0,
            line_spacing240: 240,
            space_before_emu: 0,
            space_after_emu: 0,
        }
    }

    #[test]
    fn unknown_paragraph_is_error() {
        let req = LayoutRequest {
            geometry: PageGeometry::gost_a4(),
            paragraphs: vec![para("a", "Текст", Align::Left)],
            compat: Default::default(),
        };
        let res = layout(&req).unwrap();
        let e = export_pdf(&req.geometry, &[], &res.pages).unwrap_err();
        assert!(matches!(e, PdfError::Mismatch(_)));
        assert!(!e.to_string().contains("Текст"));
    }

    #[test]
    fn justify_spacing_goes_after_spaces() {
        let req = LayoutRequest {
            geometry: PageGeometry::gost_a4(),
            paragraphs: vec![para("a", &"слово ".repeat(40), Align::Justify)],
            compat: Default::default(),
        };
        let res = layout(&req).unwrap();
        let fonts = font_set().unwrap();
        let pg = paragraph_glyphs(fonts, &req.paragraphs[0]).unwrap();
        let line = &res.pages[0].lines[0];
        assert!(line.extra_word_spacing_emu > 0);
        let mut reg = FontRegistry::default();
        let segs = line_segments(fonts, &mut reg, &pg, line).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].x_emu, i64::from(line.x_emu));
        let adjusts = segs[0]
            .parts
            .iter()
            .filter(|p| matches!(p, TjPart::Adjust(_)))
            .count();
        // Пробелы видимой части строки (висячий в конце не входит).
        let spaces = pg.text.encode_utf16().collect::<Vec<_>>()
            [line.start as usize..line.body_end as usize]
            .iter()
            .filter(|&&u| u == u16::from(b' '))
            .count();
        assert_eq!(adjusts, spaces);
    }
}
