//! K7 (S0-24; RISK-1, IO-8; ADR-0001): PDF из раскладки.
//!
//! PDF корпуса раскладки разбирается собственным кодом (`common/pdf.rs`) и сверяется
//! с `LayoutResult`:
//! - число и размер страниц;
//! - начало и базовая линия каждой строки, а также её конец (начало + ширина `widthEmu`) —
//!   с допуском 0,01 пт; отрезки строки идут вплотную;
//! - текст строки, восстановленный через ToUnicode, совпадает с текстом абзаца;
//! - все шрифты встроены: Type0 → CIDFontType2 → FontFile2, других шрифтов нет, `fsType`
//!   подмножества равен исходному;
//! - два экспорта одного документа побайтово равны.

// Помощники теста (не `#[test]`) clippy считает рабочим кодом; паника в них — провал теста
// с пояснением (clippy.toml, S0-01).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use common::pdf::{Document, Obj, TextSegment, TjItem, text_blocks, to_unicode, widths};
use rdk_io_pdf::{export_pdf, is_invisible};
use rdk_layout::corpus::{SECTIONS_100_PAGES, synthetic_contract};
use rdk_layout::{
    Align, LayoutRequest, LayoutResult, LineBox, PageGeometry, ParagraphInput, RunInput, layout,
};

const EMU_PER_PT: f64 = 12_700.0;
/// Допуск K7, пт.
const TOL: f64 = 0.01;

/// Ожидаемый текст строки: видимая часть `[start, bodyEnd)` без символов, которые PDF не
/// рисует (правило — `rdk_io_pdf::is_invisible`, описано в `src/export.rs`), и дефис
/// мягкого переноса.
fn expected_text(p: &ParagraphInput, line: &LineBox) -> String {
    let text: String = p.runs.iter().map(|r| r.text.as_str()).collect();
    let units: Vec<u16> = text.encode_utf16().collect();
    let body = String::from_utf16(&units[line.start as usize..line.body_end as usize]).unwrap();
    let mut s: String = body.chars().filter(|c| !is_invisible(*c)).collect();
    if line.hyphen {
        s.push('-');
    }
    s
}

/// Шрифт страницы: имя ресурса → (ToUnicode, ширины W).
struct PdfFont {
    to_unicode: BTreeMap<u16, String>,
    widths: BTreeMap<u16, f64>,
    default_width: f64,
}

fn page_fonts(doc: &Document, page: &Obj) -> BTreeMap<String, PdfFont> {
    let resources = doc.resolve(page.get("Resources").unwrap());
    let fonts = doc.resolve(resources.get("Font").unwrap());
    let mut out = BTreeMap::new();
    for (name, r) in fonts.dict() {
        let type0 = doc.resolve(r);
        assert_eq!(type0.get("Subtype").unwrap().name(), "Type0");
        assert_eq!(type0.get("Encoding").unwrap().name(), "Identity-H");
        let cid = doc.resolve(&type0.get("DescendantFonts").unwrap().array()[0]);
        let cmap = doc.resolve(type0.get("ToUnicode").unwrap()).stream_data();
        out.insert(
            name.clone(),
            PdfFont {
                to_unicode: to_unicode(cmap),
                widths: widths(cid.get("W").map_or(&[][..], Obj::array)),
                default_width: cid.get("DW").map_or(1000.0, Obj::num),
            },
        );
    }
    out
}

/// Текст отрезка и его ширина в пунктах.
fn decode(seg: &TextSegment, font: &PdfFont) -> (String, f64) {
    let mut text = String::new();
    let mut advance = 0.0; // в 1/1000 кегля
    for item in &seg.items {
        match item {
            TjItem::Codes(bytes) => {
                assert_eq!(bytes.len() % 2, 0, "коды Identity-H — по 2 байта");
                for c in bytes.chunks(2) {
                    let cid = u16::from_be_bytes([c[0], c[1]]);
                    assert_ne!(cid, 0, ".notdef в тексте");
                    if let Some(t) = font.to_unicode.get(&cid) {
                        text.push_str(t);
                    }
                    advance += font.widths.get(&cid).copied().unwrap_or(font.default_width);
                }
            }
            TjItem::Adjust(a) => advance -= a,
        }
    }
    (text, advance / 1000.0 * seg.size)
}

/// Полная проверка K7 одного документа. Возвращает число проверенных строк.
fn check_k7(req: &LayoutRequest, res: &LayoutResult) -> usize {
    let bytes = export_pdf(&req.geometry, &req.paragraphs, &res.pages).unwrap();
    // Детерминизм: второй экспорт побайтово равен первому.
    let again = export_pdf(&req.geometry, &req.paragraphs, &res.pages).unwrap();
    assert!(bytes == again, "экспорт не детерминирован");

    let doc = Document::parse(&bytes);
    check_fonts_embedded(&doc);
    let pages = doc.pages();
    assert_eq!(pages.len(), res.pages.len(), "число страниц");

    let g = &req.geometry;
    let page_w = f64::from(g.width_emu) / EMU_PER_PT;
    let page_h = f64::from(g.height_emu) / EMU_PER_PT;
    let by_id: BTreeMap<&str, &ParagraphInput> =
        req.paragraphs.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut checked = 0;
    for (page, layout_page) in pages.iter().zip(&res.pages) {
        let mb: Vec<f64> = page
            .get("MediaBox")
            .unwrap()
            .array()
            .iter()
            .map(Obj::num)
            .collect();
        assert!(mb[0] == 0.0 && mb[1] == 0.0);
        assert!((mb[2] - page_w).abs() <= TOL && (mb[3] - page_h).abs() <= TOL);

        let fonts = page_fonts(&doc, page);
        let content = doc.resolve(page.get("Contents").unwrap()).stream_data();
        let blocks = text_blocks(content);
        let lines: Vec<(&LineBox, String)> = layout_page
            .lines
            .iter()
            .map(|l| (l, expected_text(by_id[l.paragraph_id.as_str()], l)))
            .filter(|(_, t)| !t.is_empty())
            .collect();
        assert_eq!(
            blocks.len(),
            lines.len(),
            "стр. {}: число строк",
            layout_page.index
        );
        for (block, (line, expected)) in blocks.iter().zip(&lines) {
            let x = f64::from(line.x_emu) / EMU_PER_PT;
            let y = page_h - f64::from(line.baseline_emu) / EMU_PER_PT;
            let end = f64::from(line.x_emu + line.width_emu) / EMU_PER_PT;
            let first = &block[0];
            assert!(
                (first.x - x).abs() <= TOL,
                "начало строки: {} вместо {x}",
                first.x
            );
            let mut text = String::new();
            let mut pos = first.x;
            for seg in block {
                assert!(
                    (seg.y - y).abs() <= TOL,
                    "базовая линия: {} вместо {y}",
                    seg.y
                );
                assert!((seg.x - pos).abs() <= TOL, "разрыв между отрезками строки");
                let font = fonts
                    .get(&seg.font)
                    .expect("шрифт отрезка не в ресурсах страницы");
                let (t, w) = decode(seg, font);
                text.push_str(&t);
                pos = seg.x + w;
            }
            assert!((pos - end).abs() <= TOL, "конец строки: {pos} вместо {end}");
            assert_eq!(&text, expected, "текст строки (ToUnicode)");
            checked += 1;
        }
    }
    checked
}

/// Все шрифты встроены: только Type0 с CIDFontType2 и FontFile2; `fsType` сохранён.
fn check_fonts_embedded(doc: &Document) {
    let fonts = rdk_layout::font_set().unwrap();
    let mut type0 = 0;
    for obj in doc.objects.values() {
        let (Obj::Dict(d) | Obj::Stream(d, _)) = obj else {
            continue;
        };
        match d.get("Type").map(Obj::name) {
            Some("Font") => {
                let sub = d["Subtype"].name();
                assert!(
                    sub == "Type0" || sub == "CIDFontType2",
                    "невстроенный или простой шрифт: {sub}"
                );
                type0 += usize::from(sub == "Type0");
                if sub == "Type0" {
                    check_glyphs(doc, obj, fonts);
                }
            }
            Some("FontDescriptor") => {
                assert!(!d.contains_key("FontFile") && !d.contains_key("FontFile3"));
                let file = doc.resolve(&d["FontFile2"]).stream_data();
                assert!(file.starts_with(&[0, 1, 0, 0]), "FontFile2 — не TrueType");
                let face = ttf_parser::Face::parse(file, 0).expect("подмножество разбирается");
                let os2 = face
                    .raw_face()
                    .table(ttf_parser::Tag::from_bytes(b"OS/2"))
                    .expect("в подмножестве есть OS/2 (fsType)");
                // Имя подмножества «ABCDEF+PostScript»: исходный файл — по имени PostScript.
                let name = d["FontName"].name();
                let (tag, ps) = name.split_once('+').expect("метка подмножества");
                assert!(tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()));
                let original = fonts_by_ps(fonts, ps);
                let orig_os2 = ttf_parser::RawFace::parse(original, 0)
                    .unwrap()
                    .table(ttf_parser::Tag::from_bytes(b"OS/2"))
                    .unwrap();
                assert_eq!(os2, orig_os2, "{ps}: OS/2 (fsType) изменён");
            }
            _ => {}
        }
    }
    assert!(type0 > 0, "в PDF нет шрифтов");
}

/// Исходный файл поставляемого шрифта по имени PostScript.
fn fonts_by_ps(fonts: &rdk_layout::FontSet, ps: &str) -> &'static [u8] {
    for family in ["Times New Roman", "Arial", "Courier New"] {
        for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
            let id = fonts.resolve(family, bold, italic).face;
            let data = fonts.face_data(id).unwrap();
            let face = ttf_parser::Face::parse(data, 0).unwrap();
            let name: Option<String> = face
                .names()
                .into_iter()
                .filter(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
                .find_map(|n| n.to_string());
            if name.as_deref() == Some(ps) {
                return data;
            }
        }
    }
    panic!("нет поставляемого шрифта {ps}");
}

#[test]
fn k7_short_contract() {
    let req = synthetic_contract(2, 7);
    let res = layout(&req).unwrap();
    let n = check_k7(&req, &res);
    assert!(n > 20, "проверено строк: {n}");
}

#[test]
fn k7_100_page_contract() {
    let req = synthetic_contract(SECTIONS_100_PAGES, 2026);
    let res = layout(&req).unwrap();
    assert!(res.pages.len() >= 100);
    let n = check_k7(&req, &res);
    assert!(n > 2000, "проверено строк: {n}");
    // В корпусе есть строки с выравниванием по ширине и с дефисом мягкого переноса.
    let lines = res.pages.iter().flat_map(|p| &p.lines);
    assert!(lines.clone().any(|l| l.extra_word_spacing_emu > 0));
    assert!(lines.clone().any(|l| l.hyphen));
}

fn run(text: &str, family: &str, size: u16, bold: bool, italic: bool) -> RunInput {
    RunInput {
        text: text.to_owned(),
        font_family: family.to_owned(),
        size_half_pt: size,
        bold,
        italic,
    }
}

fn para(id: &str, runs: Vec<RunInput>, align: Align, indent: i32) -> ParagraphInput {
    ParagraphInput {
        id: id.to_owned(),
        runs,
        align,
        first_line_indent_emu: indent,
        line_spacing240: 276,
        space_before_emu: 0,
        space_after_emu: 50_800,
    }
}

/// Особые случаи: начертания и гарнитуры в одной строке, разные кегли, принудительный разрыв,
/// табуляция, мягкие переносы, неразрывные пробелы, символ без глифа, все выравнивания.
#[test]
fn k7_special_cases() {
    let shy = "пред\u{00AD}усмот\u{00AD}рен\u{00AD}ных ".repeat(30);
    let req = LayoutRequest {
        geometry: PageGeometry::gost_a4(),
        paragraphs: vec![
            para(
                "a",
                vec![
                    run("Обычный ", "Times New Roman", 28, false, false),
                    run("жирный ", "Times New Roman", 28, true, false),
                    run("курсив ", "Times New Roman", 28, false, true),
                    run("жирный курсив ", "Times New Roman", 28, true, true),
                    run("Arial ", "Arial", 24, false, false),
                    run("Courier\tтаб ", "Courier New", 20, false, false),
                    run("крупно ", "Times New Roman", 40, false, false),
                    run("1\u{00A0}000 ₽ ✓ 😀 ", "Times New Roman", 28, false, false),
                ],
                Align::Justify,
                450_000,
            ),
            para(
                "b",
                vec![run(&shy, "Times New Roman", 28, false, false)],
                Align::Justify,
                450_000,
            ),
            para(
                "c",
                vec![run(
                    "Первая строка\nвторая строка\u{2028}третья строка\n",
                    "Times New Roman",
                    28,
                    false,
                    false,
                )],
                Align::Center,
                0,
            ),
            para(
                "d",
                vec![run("По правому краю", "Arial", 28, false, true)],
                Align::Right,
                0,
            ),
            para("e", Vec::new(), Align::Left, 0),
            para(
                "f",
                vec![run(
                    &"Выступ ".repeat(30),
                    "Times New Roman",
                    28,
                    false,
                    false,
                )],
                Align::Left,
                -360_000,
            ),
        ],
        compat: Default::default(),
    };
    let res = layout(&req).unwrap();
    assert!(res.pages.iter().flat_map(|p| &p.lines).any(|l| l.hyphen));
    let n = check_k7(&req, &res);
    assert!(n >= 10, "проверено строк: {n}");
}

/// Экспорт сеанса раскладки после правки равен экспорту полной раскладки того же документа.
#[test]
fn session_export_equals_full_layout_export() {
    let req = synthetic_contract(2, 7);
    let (mut session, _) = rdk_layout::LayoutSession::open(req.clone()).unwrap();
    let mut p = req.paragraphs[2].clone();
    p.runs[0].text.push_str(" дополнительный текст");
    session
        .update(&rdk_layout::LayoutPatch {
            session_id: String::new(),
            upsert: vec![p.clone()],
            remove: Vec::new(),
            order: None,
        })
        .unwrap();
    let from_session =
        export_pdf(&session.geometry(), session.paragraphs(), session.pages()).unwrap();
    let mut edited = req.clone();
    edited.paragraphs[2] = p;
    let full = layout(&edited).unwrap();
    let from_full = export_pdf(&edited.geometry, &edited.paragraphs, &full.pages).unwrap();
    assert!(from_session == from_full);
}

/// Контур глифа как список команд (для сравнения глифа подмножества с исходным).
#[derive(Default)]
struct Outline(Vec<String>);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(format!("M{x},{y}"));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(format!("L{x},{y}"));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.push(format!("Q{x1},{y1},{x},{y}"));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.push(format!("C{x1},{y1},{x2},{y2},{x},{y}"));
    }
    fn close(&mut self) {
        self.0.push("Z".to_owned());
    }
}

fn outline(face: &ttf_parser::Face<'_>, gid: u16) -> (Vec<String>, Option<u16>) {
    let mut o = Outline::default();
    face.outline_glyph(ttf_parser::GlyphId(gid), &mut o);
    (o.0, face.glyph_hor_advance(ttf_parser::GlyphId(gid)))
}

/// Рисуются нужные глифы: CID → CIDToGIDMap → глиф подмножества из FontFile2.
/// - ширина `W[cid]` равна advance width этого глифа подмножества;
/// - если ToUnicode даёт один символ, глиф подмножества совпадает (контур и ширина) с глифом
///   этого символа по `cmap` исходного шрифта; символа нет в шрифте — глиф .notdef.
fn check_glyphs(doc: &Document, type0: &Obj, fonts: &rdk_layout::FontSet) {
    let cid_font = doc.resolve(&type0.get("DescendantFonts").unwrap().array()[0]);
    let map: Vec<u16> = doc
        .resolve(cid_font.get("CIDToGIDMap").unwrap())
        .stream_data()
        .chunks(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    assert_eq!(map.first(), Some(&0), "CID 0 — .notdef");
    let desc = doc.resolve(cid_font.get("FontDescriptor").unwrap());
    let subset =
        ttf_parser::Face::parse(doc.resolve(desc.get("FontFile2").unwrap()).stream_data(), 0)
            .unwrap();
    let (_, ps) = desc
        .get("FontName")
        .unwrap()
        .name()
        .split_once('+')
        .unwrap();
    let original = ttf_parser::Face::parse(fonts_by_ps(fonts, ps), 0).unwrap();
    let upm = f64::from(subset.units_per_em());
    let w = widths(cid_font.get("W").unwrap().array());
    let tu = to_unicode(doc.resolve(type0.get("ToUnicode").unwrap()).stream_data());
    assert_eq!(w.len() + 1, map.len(), "{ps}: ширины W — для каждого CID");
    let mut compared = 0;
    for (&cid, &width) in &w {
        let gid = map[usize::from(cid)];
        let (sub_outline, sub_adv) = outline(&subset, gid);
        let adv = f64::from(sub_adv.expect("у глифа подмножества есть ширина"));
        assert!(
            (width - adv * 1000.0 / upm).abs() < 1e-3,
            "{ps}: CID {cid}: W {width} не равна ширине глифа подмножества"
        );
        let Some(text) = tu.get(&cid) else { continue };
        let mut chars = text.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            continue;
        };
        match original.glyph_index(c) {
            None => assert_eq!(
                gid, 0,
                "{ps}: символа U+{:04X} нет в шрифте — нужен .notdef",
                c as u32
            ),
            Some(orig) => {
                assert_eq!(
                    sub_outline,
                    outline(&original, orig.0).0,
                    "{ps}: CID {cid} рисует не тот глиф, что символ U+{:04X}",
                    c as u32
                );
                assert_eq!(sub_adv, original.glyph_hor_advance(orig));
            }
        }
        compared += 1;
    }
    assert!(compared > 0, "{ps}: глифы не сверены");
}
