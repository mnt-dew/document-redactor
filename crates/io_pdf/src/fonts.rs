//! Встраивание поставляемых шрифтов в PDF (ADR-0002; S0-24, IO-8): подмножество TrueType
//! (`subsetter`) как Type0-шрифт с CIDFontType2, кодировкой Identity-H и ToUnicode.
//!
//! Коды символов в PDF (CID) — не номера глифов, а номера пар «глиф + текст кластера»:
//! один глиф может изображать разный текст (например, пробел U+0020 и неразрывный U+00A0),
//! и ToUnicode тогда восстанавливает каждый вариант точно. Номер глифа подмножества по CID
//! задаёт поток CIDToGIDMap.

use std::collections::HashMap;

use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Name, Pdf, Rect, Ref, Str};
use rdk_layout::{FaceId, FontSet};
use subsetter::GlyphRemapper;
use ttf_parser::{Face, GlyphId, Tag};

use crate::PdfError;
use crate::sfnt;

/// Начертание, использованное в документе.
pub(crate) struct UsedFace {
    pub(crate) face_id: FaceId,
    /// Имя ресурса шрифта на страницах (`F0`, `F1`, …).
    pub(crate) resource: String,
    data: &'static [u8],
    pub(crate) face: Face<'static>,
    family: String,
    /// CID − 1 → (номер глифа в исходном шрифте, текст для ToUnicode).
    cids: Vec<(u16, String)>,
    /// Номер глифа → текст → CID (поиск по `&str` без выделения памяти).
    cid_of: HashMap<u16, HashMap<String, u16>>,
}

impl UsedFace {
    /// Advance width глифа по `hmtx`, единицы шрифта (её же PDF берёт из массива `W`).
    pub(crate) fn hmtx_advance(&self, gid: u16) -> i32 {
        self.face
            .glyph_hor_advance(GlyphId(gid))
            .map_or(0, i32::from)
    }

    /// Номер глифа символа (для дефиса мягкого переноса).
    pub(crate) fn glyph_of(&self, c: char) -> Option<u16> {
        self.face.glyph_index(c).map(|g| g.0)
    }

    /// CID пары «глиф + текст»: существующий или новый.
    pub(crate) fn cid(&mut self, gid: u16, text: &str) -> Result<u16, PdfError> {
        if let Some(&cid) = self.cid_of.get(&gid).and_then(|m| m.get(text)) {
            return Ok(cid);
        }
        // CID 0 — .notdef; наибольший CID — 0xFFFE.
        let cid = u16::try_from(self.cids.len() + 1)
            .ok()
            .filter(|c| *c < u16::MAX)
            .ok_or_else(|| PdfError::Font("слишком много разных символов".to_owned()))?;
        self.cids.push((gid, text.to_owned()));
        self.cid_of
            .entry(gid)
            .or_default()
            .insert(text.to_owned(), cid);
        Ok(cid)
    }
}

/// Начертания документа в порядке первого использования (порядок детерминирован).
#[derive(Default)]
pub(crate) struct FontRegistry {
    faces: Vec<UsedFace>,
}

impl FontRegistry {
    /// Индекс начертания в реестре (добавляет при первом обращении).
    pub(crate) fn index(&mut self, fonts: &FontSet, face_id: FaceId) -> Result<usize, PdfError> {
        if let Some(i) = self.faces.iter().position(|f| f.face_id == face_id) {
            return Ok(i);
        }
        let no_face = || PdfError::Font("нет поставляемого шрифта".to_owned());
        let data = fonts.face_data(face_id).ok_or_else(no_face)?;
        let face =
            Face::parse(data, 0).map_err(|_| PdfError::Font("не удалось разобрать".to_owned()))?;
        let family = fonts.family_name(face_id).ok_or_else(no_face)?.to_owned();
        let i = self.faces.len();
        self.faces.push(UsedFace {
            face_id,
            resource: format!("F{i}"),
            data,
            face,
            family,
            cids: Vec::new(),
            cid_of: HashMap::new(),
        });
        Ok(i)
    }

    pub(crate) fn get(&self, i: usize) -> Option<&UsedFace> {
        self.faces.get(i)
    }

    pub(crate) fn get_mut(&mut self, i: usize) -> Option<&mut UsedFace> {
        self.faces.get_mut(i)
    }

    pub(crate) fn len(&self) -> usize {
        self.faces.len()
    }

    /// Пишет шрифты в PDF. `refs(i)` — ссылка на Type0-шрифт `i`, `alloc` выдаёт новые ссылки.
    pub(crate) fn write(
        &self,
        pdf: &mut Pdf,
        font_ref: impl Fn(usize) -> Ref,
        mut alloc: impl FnMut() -> Ref,
    ) -> Result<(), PdfError> {
        for (i, f) in self.faces.iter().enumerate() {
            write_face(pdf, f, font_ref(i), &mut alloc)?;
        }
        Ok(())
    }
}

/// Имя PostScript для `BaseFont`: из таблицы `name` (ID 6), только печатные ASCII без
/// разделителей PDF.
fn postscript_name(face: &Face<'_>, fallback: &str) -> String {
    let raw = face
        .names()
        .into_iter()
        .filter(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
        .find_map(|n| n.to_string())
        .unwrap_or_else(|| fallback.to_owned());
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if clean.is_empty() {
        "Font".to_owned()
    } else {
        clean
    }
}

/// Метка подмножества (6 заглавных латинских букв, ISO 32000-1, 9.6.4): FNV-1a по имени
/// шрифта и набору глифов — одинакова при одинаковом содержимом (побайтовый детерминизм).
fn subset_tag(name: &str, cids: &[(u16, String)]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |b: u8| {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    name.bytes().for_each(&mut eat);
    for (gid, text) in cids {
        gid.to_be_bytes().into_iter().for_each(&mut eat);
        text.bytes().for_each(&mut eat);
        eat(0);
    }
    (0..6)
        .map(|i| char::from(b'A' + ((h >> (i * 5)) % 26) as u8))
        .collect()
}

fn write_face(
    pdf: &mut Pdf,
    f: &UsedFace,
    type0_ref: Ref,
    alloc: &mut impl FnMut() -> Ref,
) -> Result<(), PdfError> {
    let cid_ref = alloc();
    let descriptor_ref = alloc();
    let file_ref = alloc();
    let cmap_ref = alloc();
    let map_ref = alloc();

    let upm = f32::from(f.face.units_per_em().max(1));
    let to_pdf = |v: f32| v * 1000.0 / upm;

    // Подмножество: .notdef и глифы документа; номера глифов меняются (GlyphRemapper).
    let mut remapper = GlyphRemapper::new();
    for (gid, _) in &f.cids {
        remapper.remap(*gid);
    }
    let subset = subsetter::subset(f.data, 0, &remapper)
        .map_err(|e| PdfError::Font(format!("подмножество: {e:?}")))?;
    // Права встраивания (fsType) — как в исходном файле (docs/research/fonts.md).
    let subset = match f.face.raw_face().table(Tag::from_bytes(b"OS/2")) {
        Some(os2) => sfnt::with_table(&subset, *b"OS/2", os2)?,
        None => subset,
    };

    let ps = postscript_name(&f.face, &f.family);
    let base = format!("{}+{ps}", subset_tag(&ps, &f.cids));

    // Type0 → CIDFontType2.
    pdf.type0_font(type0_ref)
        .base_font(Name(format!("{base}-Identity-H").as_bytes()))
        .encoding_predefined(Name(b"Identity-H"))
        .descendant_font(cid_ref)
        .to_unicode(cmap_ref);

    let system_info = SystemInfo {
        registry: Str(b"Adobe"),
        ordering: Str(b"Identity"),
        supplement: 0,
    };
    let widths: Vec<f32> = f
        .cids
        .iter()
        .map(|(gid, _)| to_pdf(f.hmtx_advance(*gid) as f32))
        .collect();
    let mut cid = pdf.cid_font(cid_ref);
    cid.subtype(CidFontType::Type2)
        .base_font(Name(base.as_bytes()))
        .system_info(system_info)
        .font_descriptor(descriptor_ref)
        .default_width(to_pdf(f.hmtx_advance(0) as f32))
        .cid_to_gid_map_stream(map_ref);
    if !widths.is_empty() {
        cid.widths().consecutive(1, widths);
    }
    drop(cid);

    // Описание шрифта.
    let bbox = f.face.global_bounding_box();
    let ascender = f32::from(f.face.ascender());
    let mut flags = FontFlags::SYMBOLIC;
    if f.family.contains("Serif") {
        flags |= FontFlags::SERIF;
    }
    if f.face.is_italic() {
        flags |= FontFlags::ITALIC;
    }
    if f.face.is_monospaced() {
        flags |= FontFlags::FIXED_PITCH;
    }
    let weight = f.face.weight().to_number();
    pdf.font_descriptor(descriptor_ref)
        .name(Name(base.as_bytes()))
        .flags(flags)
        .bbox(Rect::new(
            to_pdf(f32::from(bbox.x_min)),
            to_pdf(f32::from(bbox.y_min)),
            to_pdf(f32::from(bbox.x_max)),
            to_pdf(f32::from(bbox.y_max)),
        ))
        .italic_angle(f.face.italic_angle())
        .ascent(to_pdf(ascender))
        .descent(to_pdf(f32::from(f.face.descender())))
        .cap_height(to_pdf(f.face.capital_height().map_or(ascender, f32::from)))
        .stem_v(10.0 + 0.244 * (f32::from(weight) - 50.0))
        .font_file2(file_ref);

    // Файл шрифта (без сжатия: прототип; Length1 — обязателен для TrueType).
    let len1 = i32::try_from(subset.len())
        .map_err(|_| PdfError::Font("подмножество слишком велико".to_owned()))?;
    pdf.stream(file_ref, &subset).pair(Name(b"Length1"), len1);

    // CIDToGIDMap: CID → номер глифа подмножества (2 байта на CID, CID 0 → 0).
    let mut map = Vec::with_capacity((f.cids.len() + 1) * 2);
    map.extend_from_slice(&[0, 0]);
    for (gid, _) in &f.cids {
        let new = remapper
            .get(*gid)
            .ok_or_else(|| PdfError::Font("глиф не попал в подмножество".to_owned()))?;
        map.extend_from_slice(&new.to_be_bytes());
    }
    pdf.stream(map_ref, &map);

    // ToUnicode: CID → текст кластера.
    let mut cmap = UnicodeCmap::new(Name(b"Custom"), system_info);
    for (i, (_, text)) in f.cids.iter().enumerate() {
        if text.is_empty() {
            continue;
        }
        let code = u16::try_from(i + 1)
            .map_err(|_| PdfError::Font("слишком много разных символов".to_owned()))?;
        cmap.pair_with_multiple(code, text.chars());
    }
    let cmap = cmap.finish();
    pdf.cmap(cmap_ref, cmap.as_slice())
        .name(Name(b"Custom"))
        .system_info(system_info);
    Ok(())
}
