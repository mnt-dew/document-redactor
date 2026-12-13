//! Детерминированная запись контейнера (ADR-0005 п. 7, ADR-0007 п. 1, 5).
//!
//! Одинаковый вход — одинаковые байты: порядок записей задаёт вызывающий, время 1980-01-01
//! 00:00, уровень deflate 6 (`miniz_oxide`), система «Unix», права 0644, без extra-полей,
//! комментариев и ZIP64. До выдачи байтов архив проверяется тем же `SafeZip` с теми же
//! `Limits`: файл, который потом не откроется, не создаётся (NFR-3).

use std::collections::BTreeSet;
use std::io::{Cursor, Write};

use flate2::Compression;
use flate2::write::DeflateEncoder;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, System, ZipWriter};

use super::error::{ContainerError, Corruption, LimitKind};
use super::limits::{Limits, is_structured};
use super::name::check_name;
use super::read::SafeZip;

/// Уровень deflate (фиксирован: от него зависят байты файла).
const DEFLATE_LEVEL: u8 = 6;
/// Права записей (постоянные, не зависят от ОС).
const PERMISSIONS: u32 = 0o644;

/// Метод сжатия записи при записи.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Без сжатия (`mimetype` `.rdk`, уже сжатые изображения).
    Stored,
    /// Deflate.
    Deflated,
}

/// Запись для `write`.
#[derive(Debug, Clone, Copy)]
pub struct WriteEntry<'b> {
    /// Имя записи (часть OPC или путь внутри `.rdk`), без ведущего `/`.
    pub name: &'b str,
    /// Содержимое.
    pub data: &'b [u8],
    /// Метод сжатия.
    pub method: Method,
}

fn internal(part: &str) -> ContainerError {
    // Отказ самой записи (не вход вызывающего): отдельный вид ошибки, код `internal`.
    ContainerError::internal(Some(part))
}

/// Проверка входа до сжатия: имена, дубликаты, число записей, размеры.
fn precheck(entries: &[WriteEntry<'_>], limits: &Limits) -> Result<(), ContainerError> {
    if entries.len() > limits.max_entries {
        return Err(ContainerError::limit(LimitKind::Entries));
    }
    let mut keys = BTreeSet::new();
    let (mut total, mut structured) = (0u64, 0u64);
    for e in entries {
        let name = check_name(e.name.as_bytes(), limits.max_name_len)?;
        if name.is_dir {
            return Err(ContainerError::corrupted_in(Corruption::BadName, e.name));
        }
        if !keys.insert(name.key) {
            return Err(ContainerError::corrupted_in(
                Corruption::DuplicateName,
                e.name,
            ));
        }
        let size = e.data.len() as u64;
        if size > limits.max_entry_size {
            return Err(ContainerError::limit_in(LimitKind::EntrySize, e.name));
        }
        total = total.saturating_add(size);
        if total > limits.max_total {
            return Err(ContainerError::limit(LimitKind::Total));
        }
        if is_structured(e.name) {
            structured = structured.saturating_add(size);
            if structured > limits.max_structured_total {
                return Err(ContainerError::limit(LimitKind::StructuredTotal));
            }
        }
    }
    Ok(())
}

// ВНИМАНИЕ: пробное сжатие обязано давать тот же размер, что и сжатие внутри `zip`: оба идут
// через `flate2` (бэкенд `miniz_oxide`) на уровне `DEFLATE_LEVEL`. При смене версий `zip`
// или `flate2` (они закреплены через `=`) или уровня проверить, что это по-прежнему так, иначе
// запись вне порога коэффициента не пройдёт самопроверку чтением (тест
// `write_falls_back_to_stored_for_extreme_ratio`).
/// Метод, которым запись будет записана. Deflate большой записи, сжатой сильнее `max_ratio`,
/// при чтении был бы отвергнут как «бомба» (например, однотонное изображение BMP): такая запись
/// пишется без сжатия. Решение зависит только от содержимого — запись остаётся детерминированной.
fn effective_method(e: &WriteEntry<'_>, limits: &Limits) -> Method {
    let size = e.data.len() as u64;
    if e.method == Method::Stored || size <= limits.ratio_threshold {
        return e.method;
    }
    let mut enc = DeflateEncoder::new(std::io::sink(), Compression::new(u32::from(DEFLATE_LEVEL)));
    let compressed = enc
        .write_all(e.data)
        .and_then(|()| enc.try_finish())
        .map(|()| enc.total_out());
    match compressed {
        Ok(c) if size <= c.saturating_mul(limits.max_ratio) => Method::Deflated,
        _ => Method::Stored,
    }
}

/// Пишет ZIP-архив в память детерминированно (ADR-0005 п. 7).
///
/// # Errors
/// `LimitsExceeded` — вход или результат не пройдёт чтение с теми же `limits` (число записей,
/// размеры, коэффициент сжатия, размер файла); `Corrupted(BadName | DuplicateName)` —
/// недопустимое или повторяющееся имя; `Internal` — сбой самой записи.
pub fn write(entries: &[WriteEntry<'_>], limits: &Limits) -> Result<Vec<u8>, ContainerError> {
    precheck(entries, limits)?;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for e in entries {
        let (method, level) = match effective_method(e, limits) {
            Method::Stored => (CompressionMethod::Stored, None),
            Method::Deflated => (CompressionMethod::Deflated, Some(i64::from(DEFLATE_LEVEL))),
        };
        let options = SimpleFileOptions::default()
            .compression_method(method)
            .compression_level(level)
            .last_modified_time(DateTime::default())
            .system(System::Unix)
            .unix_permissions(PERMISSIONS)
            .large_file(false);
        zip.start_file(e.name, options)
            .map_err(|_| internal(e.name))?;
        zip.write_all(e.data).map_err(|_| internal(e.name))?;
    }
    let bytes = zip
        .finish()
        .map_err(|_| ContainerError::internal(None))?
        .into_inner();

    // Самопроверка: архив читается тем же кодом с теми же лимитами и даёт те же данные.
    let mut check = SafeZip::open(&bytes, limits)?;
    for e in entries {
        if check.read(e.name)? != e.data {
            return Err(internal(e.name));
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::RDK_MIMETYPE;

    fn u16_at(b: &[u8], off: usize) -> u16 {
        u16::from_le_bytes([b[off], b[off + 1]])
    }

    fn u32_at(b: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }

    fn rdk_like<'b>(doc: &'b [u8], img: &'b [u8]) -> Vec<WriteEntry<'b>> {
        vec![
            WriteEntry {
                name: "mimetype",
                data: RDK_MIMETYPE.as_bytes(),
                method: Method::Stored,
            },
            WriteEntry {
                name: "document.json",
                data: doc,
                method: Method::Deflated,
            },
            WriteEntry {
                name: "assets/0a1b.png",
                data: img,
                method: Method::Stored,
            },
        ]
    }

    #[test]
    fn deterministic_bytes() {
        let doc = br#"{"formatVersion":1,"body":[]}"#.repeat(50);
        let img = [0x89, b'P', b'N', b'G', 1, 2, 3];
        let a = write(&rdk_like(&doc, &img), &Limits::default()).unwrap();
        let doc2 = doc.clone();
        let b = write(&rdk_like(&doc2, &img), &Limits::default()).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn mimetype_first_stored_without_extra() {
        // ADR-0007 п. 1 (как ODF/EPUB): по смещению 30 — имя `mimetype`, сразу за ним — значение.
        let a = write(&rdk_like(b"{}", b"x"), &Limits::default()).unwrap();
        assert_eq!(&a[0..4], b"PK\x03\x04");
        assert_eq!(u16_at(&a, 8), 0, "метод stored");
        assert_eq!(u16_at(&a, 26), 8);
        assert_eq!(u16_at(&a, 28), 0, "без extra-поля");
        assert_eq!(&a[30..38], b"mimetype");
        assert_eq!(&a[38..38 + RDK_MIMETYPE.len()], RDK_MIMETYPE.as_bytes());
    }

    #[test]
    fn fixed_time_order_and_no_extra_fields() {
        let a = write(&rdk_like(b"{}", b"x"), &Limits::default()).unwrap();
        let eocd = a.len() - 22;
        assert_eq!(&a[eocd..eocd + 4], b"PK\x05\x06");
        assert_eq!(u16_at(&a, eocd + 20), 0, "без комментария");
        let mut p = u32_at(&a, eocd + 16) as usize;
        let mut names = Vec::new();
        for _ in 0..u16_at(&a, eocd + 10) {
            assert_eq!(&a[p..p + 4], b"PK\x01\x02");
            assert_eq!(u16_at(&a, p + 12), 0, "время 00:00");
            assert_eq!(u16_at(&a, p + 14), 0x21, "дата 1980-01-01");
            assert_eq!(u16_at(&a, p + 30), 0, "без extra-поля");
            assert_eq!(u16_at(&a, p + 32), 0, "без комментария");
            let lho = u32_at(&a, p + 42) as usize;
            assert_eq!(u16_at(&a, lho + 10), 0);
            assert_eq!(u16_at(&a, lho + 12), 0x21);
            assert_eq!(u16_at(&a, lho + 28), 0, "без extra-поля");
            let n = u16_at(&a, p + 28) as usize;
            names.push(String::from_utf8(a[p + 46..p + 46 + n].to_vec()).unwrap());
            p += 46 + n;
        }
        assert_eq!(names, ["mimetype", "document.json", "assets/0a1b.png"]);
    }

    #[test]
    fn rejects_bad_input_before_writing() {
        let l = Limits::default();
        let e = |name| WriteEntry {
            name,
            data: b"x",
            method: Method::Deflated,
        };
        assert_eq!(write(&[e("../x")], &l).unwrap_err().code(), "corrupted");
        assert!(matches!(
            write(&[e("a.xml"), e("A.XML")], &l),
            Err(ContainerError::Corrupted {
                reason: Corruption::DuplicateName,
                ..
            })
        ));
        assert!(matches!(
            write(&[e("dir/")], &l),
            Err(ContainerError::Corrupted {
                reason: Corruption::BadName,
                ..
            })
        ));
        let few = Limits {
            max_entries: 1,
            ..Limits::default()
        };
        assert_eq!(
            write(&[e("a"), e("b")], &few),
            Err(ContainerError::limit(LimitKind::Entries))
        );
        let small = Limits {
            max_entry_size: 0,
            ..Limits::default()
        };
        assert!(matches!(
            write(&[e("a")], &small),
            Err(ContainerError::LimitsExceeded {
                limit: LimitKind::EntrySize,
                ..
            })
        ));
        let tiny_file = Limits {
            max_file_size: 50,
            ..Limits::default()
        };
        assert_eq!(
            write(&[e("a.xml")], &tiny_file),
            Err(ContainerError::limit(LimitKind::FileSize))
        );
    }
}
