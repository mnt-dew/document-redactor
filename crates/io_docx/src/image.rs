//! Проверка изображений по сигнатуре (S1-14; IO-1, ADR-0005 п. 4): формат определяется по
//! первым байтам, а не по расширению; изображение не декодируется и хранится как есть. Размеры в
//! пикселях читаются только из заголовка — для лимита «≤ 100 Мпикс» и размера по умолчанию.

/// Предел размера одного изображения, байт (ADR-0005 п. 4: 32 МБ).
pub const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
/// Предел пикселей одного изображения (ADR-0005 п. 4: 100 Мпикс).
pub const MAX_PIXELS: u64 = 100_000_000;

/// Определённый формат изображения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    /// Расширение имени в `assets/`: `png`, `jpg`, `gif`, `bmp`, `emf`, `wmf`.
    pub ext: &'static str,
    /// Ширина и высота в пикселях, если заголовок их содержит (EMF и WMF — нет).
    pub pixels: Option<(u32, u32)>,
}

/// Почему изображение не принято.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageError {
    /// Сигнатура не из списка (PNG, JPEG, GIF, BMP, EMF, WMF) или заголовок повреждён.
    Unknown,
    /// Больше [`MAX_IMAGE_BYTES`].
    TooLarge,
    /// Больше [`MAX_PIXELS`] пикселей.
    TooManyPixels,
}

fn be16(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?])))
}
fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *b.get(i)?,
        *b.get(i + 1)?,
        *b.get(i + 2)?,
        *b.get(i + 3)?,
    ]))
}
fn le16(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?])))
}
fn le32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *b.get(i)?,
        *b.get(i + 1)?,
        *b.get(i + 2)?,
        *b.get(i + 3)?,
    ]))
}

/// Размеры JPEG по первому маркеру `SOFn`; `None` — маркера нет.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    loop {
        // Как libjpeg: мусорные байты до следующего 0xFF пропускаются, затем заполняющие 0xFF.
        while *b.get(i)? != 0xFF {
            i += 1;
        }
        while *b.get(i)? == 0xFF {
            i += 1;
        }
        let m = *b.get(i)?;
        i += 1;
        match m {
            // Без длины: «0xFF 0x00» (набивка), TEM, RSTn, SOI.
            0x00 | 0x01 | 0xD0..=0xD8 => continue,
            // Конец изображения и начало данных: размеры не встретились.
            0xD9 | 0xDA => return None,
            _ => {}
        }
        let seg = usize::try_from(be16(b, i)?).ok()?;
        if seg < 2 {
            return None;
        }
        // SOF0..SOF15, кроме DHT (C4), JPG (C8), DAC (CC).
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            let h = be16(b, i + 3)?;
            let w = be16(b, i + 5)?;
            return Some((w, h));
        }
        i += seg;
    }
}

/// EMF: `rclBounds` заголовка (смещение 8, пиксели устройства, границы включительно).
fn emf_size(b: &[u8]) -> Option<(u32, u32)> {
    let v = |i| le32(b, i).map(|x| i64::from(x as i32));
    let w = v(16)? - v(8)? + 1;
    let h = v(20)? - v(12)? + 1;
    Some((
        u32::try_from(w).ok().filter(|x| *x > 0)?,
        u32::try_from(h).ok().filter(|x| *x > 0)?,
    ))
}

/// WMF с «placeable»-заголовком: `bbox` (смещение 6, i16) и единиц на дюйм (смещение 14) →
/// пиксели при 96 dpi. Без такого заголовка размера нет.
fn wmf_size(b: &[u8]) -> Option<(u32, u32)> {
    if !b.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]) {
        return None;
    }
    let v = |i| le16(b, i).map(|x| i64::from(x as u16 as i16));
    let inch = i64::from(le16(b, 14)?);
    if inch == 0 {
        return None;
    }
    let px = |a: i64, c: i64| u32::try_from(((c - a).abs() * 96 / inch).max(1)).ok();
    Some((px(v(6)?, v(10)?)?, px(v(8)?, v(12)?)?))
}

/// Определяет формат по сигнатуре и проверяет лимиты.
///
/// # Errors
/// [`ImageError`]: неизвестный формат или нарушен предел.
pub fn sniff(bytes: &[u8]) -> Result<ImageInfo, ImageError> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(ImageError::TooLarge);
    }
    let unknown = ImageError::Unknown;
    let (ext, pixels): (&'static str, Option<(u32, u32)>) =
        if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
            // IHDR первым блоком.
            if bytes.get(12..16) != Some(b"IHDR".as_slice()) {
                return Err(unknown);
            }
            (
                "png",
                Some((
                    be32(bytes, 16).ok_or(unknown)?,
                    be32(bytes, 20).ok_or(unknown)?,
                )),
            )
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            // Размер обязателен: без него предел пикселей не проверить.
            ("jpg", Some(jpeg_size(bytes).ok_or(unknown)?))
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            (
                "gif",
                Some((
                    le16(bytes, 6).ok_or(unknown)?,
                    le16(bytes, 8).ok_or(unknown)?,
                )),
            )
        } else if bytes.starts_with(b"BM") {
            let dib = le32(bytes, 14).ok_or(unknown)?;
            let (w, h) = match dib {
                12 => (le16(bytes, 18), le16(bytes, 20)),
                n if n >= 40 => (
                    le32(bytes, 18),
                    // Высота со знаком (отрицательная — строки сверху вниз).
                    le32(bytes, 22).map(|v| (v as i32).unsigned_abs()),
                ),
                _ => return Err(unknown),
            };
            ("bmp", Some((w.ok_or(unknown)?, h.ok_or(unknown)?)))
        } else if le32(bytes, 0) == Some(1) && bytes.get(40..44) == Some(b" EMF".as_slice()) {
            // Первая запись EMF — заголовок (тип 1), сигнатура «EMF » по смещению 40.
            ("emf", emf_size(bytes))
        } else if bytes.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A])
            || (matches!(le16(bytes, 0), Some(1 | 2))
                && le16(bytes, 2) == Some(9)
                && matches!(le16(bytes, 4), Some(0x0100 | 0x0300)))
        {
            // WMF: «placeable» с ключом 0x9AC6CDD7 либо обычный заголовок.
            ("wmf", wmf_size(bytes))
        } else {
            return Err(unknown);
        };
    if let Some((w, h)) = pixels {
        if w == 0 || h == 0 {
            return Err(unknown);
        }
        if u64::from(w) * u64::from(h) > MAX_PIXELS {
            return Err(ImageError::TooManyPixels);
        }
    }
    Ok(ImageInfo { ext, pixels })
}
