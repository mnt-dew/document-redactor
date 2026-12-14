//! Минимальная пересборка файла TrueType (sfnt): добавление таблицы.
//!
//! `subsetter` не переносит в подмножество таблицу `OS/2` (PDF её не требует), а вместе с ней
//! пропадает поле `fsType` — права встраивания. По `docs/research/fonts.md` (раздел о
//! `fsType`, S0-24) подмножество должно сохранять исходное значение, поэтому исходная `OS/2`
//! добавляется в подмножество без изменений (в ней нет номеров глифов).

use crate::PdfError;

fn bad(what: &str) -> PdfError {
    PdfError::Font(format!("подмножество шрифта: {what}"))
}

fn u16_at(data: &[u8], at: usize) -> Result<u16, PdfError> {
    data.get(at..at + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| bad("файл обрезан"))
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, PdfError> {
    data.get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| bad("файл обрезан"))
}

/// Контрольная сумма таблицы sfnt: сумма 32-битных слов (хвост дополняется нулями).
fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, c| {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        sum.wrapping_add(u32::from_be_bytes(w))
    })
}

/// Возвращает файл шрифта `font` с таблицей `tag` = `table` (существующая таблица с тем же
/// тегом заменяется). Таблицы идут по возрастанию тега, каждая выровнена на 4 байта;
/// контрольные суммы и `head.checkSumAdjustment` пересчитываются.
pub(crate) fn with_table(font: &[u8], tag: [u8; 4], table: &[u8]) -> Result<Vec<u8>, PdfError> {
    let version = u32_at(font, 0)?;
    let count = usize::from(u16_at(font, 4)?);
    let mut tables: Vec<([u8; 4], &[u8])> = Vec::with_capacity(count + 1);
    for i in 0..count {
        let rec = 12 + 16 * i;
        let t: [u8; 4] = font
            .get(rec..rec + 4)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| bad("файл обрезан"))?;
        let offset = u32_at(font, rec + 8)? as usize;
        let length = u32_at(font, rec + 12)? as usize;
        let data = offset
            .checked_add(length)
            .and_then(|end| font.get(offset..end))
            .ok_or_else(|| bad("таблица вне файла"))?;
        if t != tag {
            tables.push((t, data));
        }
    }
    tables.push((tag, table));
    tables.sort_by_key(|(t, _)| *t);

    let n = u16::try_from(tables.len())
        .ok()
        .filter(|n| *n <= 4095)
        .ok_or_else(|| bad("слишком много таблиц"))?;
    let entry_selector = 15 - n.leading_zeros() as u16; // floor(log2 n), n >= 1
    let search_range = 16u16 << entry_selector;
    let range_shift = n * 16 - search_range;

    let mut out = Vec::with_capacity(font.len() + table.len() + 64);
    out.extend_from_slice(&version.to_be_bytes());
    out.extend_from_slice(&n.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());
    let mut offset = 12 + 16 * tables.len();
    let mut head_at = None;
    let mut body = Vec::new();
    for (t, data) in &tables {
        let mut owned = data.to_vec();
        if t == b"head" {
            // checkSumAdjustment (смещение 8) при подсчёте суммы считается нулём.
            owned
                .get_mut(8..12)
                .ok_or_else(|| bad("таблица head обрезана"))?
                .fill(0);
            head_at = Some(offset);
        }
        let len = u32::try_from(owned.len()).map_err(|_| bad("таблица слишком велика"))?;
        let off = u32::try_from(offset).map_err(|_| bad("файл слишком велик"))?;
        out.extend_from_slice(t);
        out.extend_from_slice(&checksum(&owned).to_be_bytes());
        out.extend_from_slice(&off.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
        let padded = owned.len().div_ceil(4) * 4;
        owned.resize(padded, 0);
        offset += padded;
        body.extend_from_slice(&owned);
    }
    out.extend_from_slice(&body);
    if let Some(at) = head_at {
        let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        out.get_mut(at + 8..at + 12)
            .ok_or_else(|| bad("таблица head обрезана"))?
            .copy_from_slice(&adjustment.to_be_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
        ttf_parser::RawFace::parse(font, 0)
            .ok()?
            .table(ttf_parser::Tag::from_bytes(tag))
    }

    #[test]
    fn adds_and_replaces_table_keeping_font_valid() {
        let fonts = rdk_layout::font_set().unwrap();
        let face = fonts.resolve("Times New Roman", false, false).face;
        let data = fonts.face_data(face).unwrap();
        let os2 = table(data, b"OS/2").unwrap().to_vec();
        let out = with_table(data, *b"zzzz", b"abc").unwrap();
        assert_eq!(table(&out, b"zzzz").unwrap(), b"abc");
        assert_eq!(table(&out, b"OS/2").unwrap(), os2.as_slice());
        assert!(ttf_parser::Face::parse(&out, 0).is_ok());
        // Сумма всего файла с поправкой head — 0xB1B0AFBA.
        assert_eq!(checksum(&out), 0xB1B0_AFBA);
        let replaced = with_table(&out, *b"zzzz", b"defgh").unwrap();
        assert_eq!(table(&replaced, b"zzzz").unwrap(), b"defgh");
        assert_eq!(u16_at(&replaced, 4).unwrap(), u16_at(&out, 4).unwrap());
        assert!(with_table(&data[..20], *b"zzzz", b"").is_err());
    }
}
