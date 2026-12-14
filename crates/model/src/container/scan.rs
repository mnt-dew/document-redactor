//! Разбор структуры ZIP без распаковки (ADR-0005 п. 3). Формат — APPNOTE.TXT (PKWARE), 6.3.x.
//!
//! Принимается только «правильно уложенный» архив:
//! `[локальный заголовок + данные (+ дескриптор)]* центральный каталог [ZIP64 EOCD + локатор] EOCD [комментарий]`,
//! где каждая часть начинается ровно там, где кончилась предыдущая, а первая запись — с нуля.
//! Так одной проверкой исключаются данные перед первой записью, перекрывающиеся записи,
//! спрятанные между записями данные и вторая EOCD вне сжатых данных.

use std::collections::BTreeSet;

use super::error::{ContainerError, Corruption, LimitKind};
use super::limits::{Limits, is_structured};
use super::name::check_name;

const SIG_LOCAL: [u8; 4] = *b"PK\x03\x04";
const SIG_CENTRAL: [u8; 4] = *b"PK\x01\x02";
const SIG_EOCD: [u8; 4] = *b"PK\x05\x06";
const SIG_ZIP64_EOCD: [u8; 4] = *b"PK\x06\x06";
const SIG_ZIP64_LOCATOR: [u8; 4] = *b"PK\x06\x07";
const SIG_DESCRIPTOR: [u8; 4] = *b"PK\x07\x08";

const EOCD_LEN: usize = 22;
const LOCATOR_LEN: usize = 20;
const ZIP64_EOCD_MIN_LEN: usize = 56;
const CENTRAL_LEN: usize = 46;
const LOCAL_LEN: usize = 30;
const ZIP64_EXTRA_ID: u16 = 0x0001;

const M16: u16 = 0xFFFF;
const M32: u32 = 0xFFFF_FFFF;

/// Флаги общего назначения.
const FLAG_ENCRYPTED: u16 = 1 << 0;
const FLAG_DESCRIPTOR: u16 = 1 << 3;
const FLAG_STRONG_ENCRYPTION: u16 = 1 << 6;
const FLAG_MASKED_HEADERS: u16 = 1 << 13;
/// Значимые биты флагов, которые обязаны совпадать в локальном заголовке и каталоге: шифрование
/// (0), дескриптор данных (3), усиленное шифрование (6), маскирование заголовков (13). Прочие
/// (уровень сжатия 1–2, UTF-8 — 11) разные писатели ставят по-разному и на разбор не влияют.
const FLAGS_SIGNIFICANT: u16 =
    FLAG_ENCRYPTED | FLAG_DESCRIPTOR | FLAG_STRONG_ENCRYPTION | FLAG_MASKED_HEADERS;

/// Метод сжатия записи.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RawMethod {
    Stored,
    Deflated,
}

/// Запись после разбора структуры.
#[derive(Debug, Clone)]
pub(crate) struct RawEntry {
    pub name: String,
    pub key: String,
    pub is_dir: bool,
    pub method: RawMethod,
    pub flags: u16,
    pub crc32: u32,
    pub raw_name: Vec<u8>,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub header_offset: u64,
    pub data_offset: u64,
}

fn corrupt(reason: Corruption) -> ContainerError {
    ContainerError::corrupted(reason)
}

/// Байты `[off, off + len)` или ошибка `reason`.
fn slice(b: &[u8], off: u64, len: u64, reason: Corruption) -> Result<&[u8], ContainerError> {
    let start = usize::try_from(off).map_err(|_| corrupt(reason))?;
    let len = usize::try_from(len).map_err(|_| corrupt(reason))?;
    let end = start.checked_add(len).ok_or_else(|| corrupt(reason))?;
    b.get(start..end).ok_or_else(|| corrupt(reason))
}

fn u16_at(b: &[u8], off: usize) -> u16 {
    match b.get(off..off + 2) {
        Some(&[x, y]) => u16::from_le_bytes([x, y]),
        _ => 0,
    }
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    match b.get(off..off + 4) {
        Some(&[a, c, d, e]) => u32::from_le_bytes([a, c, d, e]),
        _ => 0,
    }
}

fn u64_at(b: &[u8], off: usize) -> u64 {
    let lo = u64::from(u32_at(b, off));
    let hi = u64::from(u32_at(b, off + 4));
    lo | (hi << 32)
}

fn has_sig(b: &[u8], off: usize, sig: [u8; 4]) -> bool {
    b.get(off..off + 4) == Some(&sig[..])
}

/// Встречается ли где-либо в `b` одна из сигнатур.
fn contains_any(b: &[u8], sigs: &[[u8; 4]]) -> bool {
    b.windows(4).any(|w| sigs.iter().any(|s| w == s))
}

/// Конец центрального каталога после проверки EOCD и ZIP64.
struct Directory {
    entries: u64,
    cd_offset: u64,
    cd_end: u64,
    /// Размер каталога, заявленный в EOCD (или в ZIP64 EOCD).
    cd_size: u64,
}

/// Находит единственную EOCD и, если нужно, ZIP64 EOCD (ADR-0005 п. 3).
fn find_directory(b: &[u8], limits: &Limits) -> Result<Directory, ContainerError> {
    let len = b.len();
    if len < EOCD_LEN {
        return Err(corrupt(Corruption::NoEndOfCentralDirectory));
    }
    // EOCD ищется с конца; комментарий архива — до 65 535 байт, и EOCD должна заканчиваться
    // ровно с концом комментария.
    let lowest = len.saturating_sub(EOCD_LEN + usize::from(M16));
    let pos = (lowest..=len - EOCD_LEN)
        .rev()
        .find(|&p| has_sig(b, p, SIG_EOCD) && p + EOCD_LEN + usize::from(u16_at(b, p + 20)) == len)
        .ok_or_else(|| corrupt(Corruption::NoEndOfCentralDirectory))?;
    // Сигнатуры ZIP в комментарии — вторая EOCD или спрятанный архив (полиглот).
    let comment = b.get(pos + EOCD_LEN..).unwrap_or_default();
    if contains_any(
        comment,
        &[
            SIG_EOCD,
            SIG_ZIP64_EOCD,
            SIG_ZIP64_LOCATOR,
            SIG_CENTRAL,
            SIG_LOCAL,
        ],
    ) {
        return Err(corrupt(Corruption::MultipleEndOfCentralDirectory));
    }

    let disk = u16_at(b, pos + 4);
    let cd_disk = u16_at(b, pos + 6);
    let entries_disk = u16_at(b, pos + 8);
    let entries = u16_at(b, pos + 10);
    let cd_size = u32_at(b, pos + 12);
    let cd_offset = u32_at(b, pos + 16);
    let needs_zip64 = disk == M16
        || cd_disk == M16
        || entries_disk == M16
        || entries == M16
        || cd_size == M32
        || cd_offset == M32;
    let has_locator = pos >= LOCATOR_LEN && has_sig(b, pos - LOCATOR_LEN, SIG_ZIP64_LOCATOR);
    let plain_fits = u64::from(cd_offset) + u64::from(cd_size) == pos as u64;

    let dir = if needs_zip64 || (has_locator && !plain_fits) {
        if !has_locator {
            return Err(corrupt(Corruption::BadZip64));
        }
        let loc = pos - LOCATOR_LEN;
        if u32_at(b, loc + 4) != 0 || u32_at(b, loc + 16) > 1 {
            return Err(corrupt(Corruption::MultiDisk));
        }
        let z_off = u64_at(b, loc + 8);
        let rec = slice(b, z_off, ZIP64_EOCD_MIN_LEN as u64, Corruption::BadZip64)?;
        if !has_sig(rec, 0, SIG_ZIP64_EOCD) {
            return Err(corrupt(Corruption::BadZip64));
        }
        // Запись ZIP64 EOCD версии 1 — ровно 44 байта после поля размера (без расширяемых данных)
        // и кончается ровно на локаторе.
        let rec_size = u64_at(rec, 4);
        if rec_size != (ZIP64_EOCD_MIN_LEN - 12) as u64
            || z_off.checked_add(12).and_then(|x| x.checked_add(rec_size)) != Some(loc as u64)
        {
            return Err(corrupt(Corruption::BadZip64));
        }
        let z_disk = u32_at(rec, 16);
        let z_cd_disk = u32_at(rec, 20);
        let z_entries_disk = u64_at(rec, 24);
        let z_entries = u64_at(rec, 32);
        let z_cd_size = u64_at(rec, 40);
        let z_cd_offset = u64_at(rec, 48);
        if z_disk != 0 || z_cd_disk != 0 {
            return Err(corrupt(Corruption::MultiDisk));
        }
        // Значения EOCD — либо маркер, либо равны значениям ZIP64.
        let agree16 = |v: u16, z: u64| v == M16 || u64::from(v) == z;
        let agree32 = |v: u32, z: u64| v == M32 || u64::from(v) == z;
        if !agree16(disk, 0)
            || !agree16(cd_disk, 0)
            || !agree16(entries_disk, z_entries_disk)
            || !agree16(entries, z_entries)
            || !agree32(cd_size, z_cd_size)
            || !agree32(cd_offset, z_cd_offset)
        {
            return Err(corrupt(Corruption::BadZip64));
        }
        if z_entries_disk != z_entries {
            return Err(corrupt(Corruption::MultiDisk));
        }
        Directory {
            entries: z_entries,
            cd_offset: z_cd_offset,
            cd_end: z_off,
            cd_size: z_cd_size,
        }
    } else {
        if disk != 0 || cd_disk != 0 || entries_disk != entries {
            return Err(corrupt(Corruption::MultiDisk));
        }
        Directory {
            entries: u64::from(entries),
            cd_offset: u64::from(cd_offset),
            cd_end: pos as u64,
            cd_size: u64::from(cd_size),
        }
    };

    // Число записей проверяется до разбора каталога: 100 000 записей отвергаются сразу.
    if dir.entries > limits.max_entries as u64 {
        return Err(ContainerError::limit(LimitKind::Entries));
    }
    // Каталог занимает ровно [cd_offset, cd_end).
    let cd = slice(
        b,
        dir.cd_offset,
        dir.cd_end
            .checked_sub(dir.cd_offset)
            .ok_or_else(|| corrupt(Corruption::BadCentralDirectory))?,
        Corruption::BadCentralDirectory,
    )?;
    if dir.cd_offset + cd.len() as u64 != dir.cd_end {
        return Err(corrupt(Corruption::BadCentralDirectory));
    }
    // Размер каталога в EOCD не должен лгать: иной читатель мог бы увидеть другой каталог.
    if dir.cd_end.checked_sub(dir.cd_offset) != Some(dir.cd_size) {
        return Err(corrupt(Corruption::BadCentralDirectory));
    }
    Ok(dir)
}

/// Значения из extra-поля ZIP64 (0x0001): заполняет те поля, что равны маркеру, по порядку
/// APPNOTE 4.5.3: распакованный размер, сжатый размер, смещение заголовка, номер диска.
struct Zip64Fields<'a> {
    uncompressed: &'a mut u64,
    compressed: &'a mut u64,
    offset: Option<&'a mut u64>,
    disk: Option<&'a mut u32>,
}

/// Разбирает extra-поля: каждое должно точно укладываться; ZIP64 — не больше одного.
fn parse_extra(extra: &[u8], reason: Corruption, f: Zip64Fields<'_>) -> Result<(), ContainerError> {
    let mut zip64: Option<&[u8]> = None;
    let mut p = 0usize;
    while p < extra.len() {
        if extra.len() - p < 4 {
            return Err(corrupt(reason));
        }
        let id = u16_at(extra, p);
        let size = usize::from(u16_at(extra, p + 2));
        let data = extra
            .get(p + 4..p + 4 + size)
            .ok_or_else(|| corrupt(reason))?;
        if id == ZIP64_EXTRA_ID {
            if zip64.is_some() {
                return Err(corrupt(Corruption::BadZip64));
            }
            zip64 = Some(data);
        }
        p += 4 + size;
    }

    let mut q = 0usize;
    let mut take8 = |slot: &mut u64| -> Result<(), ContainerError> {
        let data = zip64.ok_or_else(|| corrupt(Corruption::BadZip64))?;
        if data.len() < q + 8 {
            return Err(corrupt(Corruption::BadZip64));
        }
        *slot = u64_at(data, q);
        q += 8;
        Ok(())
    };
    if *f.uncompressed == u64::from(M32) {
        take8(f.uncompressed)?;
    }
    if *f.compressed == u64::from(M32) {
        take8(f.compressed)?;
    }
    if let Some(off) = f.offset
        && *off == u64::from(M32)
    {
        take8(off)?;
    }
    if let Some(disk) = f.disk
        && *disk == u32::from(M16)
    {
        let data = zip64.ok_or_else(|| corrupt(Corruption::BadZip64))?;
        if data.len() < q + 4 {
            return Err(corrupt(Corruption::BadZip64));
        }
        *disk = u32_at(data, q);
    }
    Ok(())
}

/// Разбирает центральный каталог, проверяет имена, флаги, методы и заявленные размеры.
fn parse_central(
    b: &[u8],
    dir: &Directory,
    limits: &Limits,
) -> Result<Vec<RawEntry>, ContainerError> {
    let bad = || corrupt(Corruption::BadCentralDirectory);
    let mut entries = Vec::new();
    let mut keys = BTreeSet::new();
    let mut declared_total: u64 = 0;
    let mut declared_structured: u64 = 0;
    let mut p = dir.cd_offset;
    for _ in 0..dir.entries {
        let h = slice(b, p, CENTRAL_LEN as u64, Corruption::BadCentralDirectory)?;
        if !has_sig(h, 0, SIG_CENTRAL) {
            return Err(bad());
        }
        let flags = u16_at(h, 8);
        let method = u16_at(h, 10);
        let mut compressed = u64::from(u32_at(h, 20));
        let mut uncompressed = u64::from(u32_at(h, 24));
        let name_len = u64::from(u16_at(h, 28));
        let extra_len = u64::from(u16_at(h, 30));
        let comment_len = u64::from(u16_at(h, 32));
        let mut disk = u32::from(u16_at(h, 34));
        let mut offset = u64::from(u32_at(h, 42));

        let name_off = p + CENTRAL_LEN as u64;
        let raw_name = slice(b, name_off, name_len, Corruption::BadCentralDirectory)?;
        let extra = slice(
            b,
            name_off + name_len,
            extra_len,
            Corruption::BadCentralDirectory,
        )?;
        let comment = slice(
            b,
            name_off + name_len + extra_len,
            comment_len,
            Corruption::BadCentralDirectory,
        )?;
        // Сигнатуры конца каталога в имени, extra-поле или комментарии записи — попытка подсунуть
        // другим читателям иной каталог. Ищем только там: в фиксированных полях (CRC, размеры,
        // смещения) случайные совпадения допустимы.
        if [raw_name, extra, comment]
            .iter()
            .any(|f| contains_any(f, &[SIG_EOCD, SIG_ZIP64_EOCD, SIG_ZIP64_LOCATOR]))
        {
            return Err(corrupt(Corruption::MultipleEndOfCentralDirectory));
        }
        parse_extra(
            extra,
            Corruption::BadCentralDirectory,
            Zip64Fields {
                uncompressed: &mut uncompressed,
                compressed: &mut compressed,
                offset: Some(&mut offset),
                disk: Some(&mut disk),
            },
        )?;
        p = name_off + name_len + extra_len + comment_len;
        if p > dir.cd_end {
            return Err(bad());
        }

        let name = check_name(raw_name, limits.max_name_len)?;
        let part = name.name.as_str();
        if disk != 0 {
            return Err(corrupt(Corruption::MultiDisk));
        }
        if flags & (FLAG_ENCRYPTED | FLAG_STRONG_ENCRYPTION | FLAG_MASKED_HEADERS) != 0 {
            return Err(ContainerError::corrupted_in(Corruption::Encrypted, part));
        }
        let method = match method {
            0 => RawMethod::Stored,
            8 => RawMethod::Deflated,
            _ => {
                return Err(ContainerError::corrupted_in(
                    Corruption::UnsupportedMethod,
                    part,
                ));
            }
        };
        if method == RawMethod::Stored && compressed != uncompressed {
            return Err(ContainerError::corrupted_in(Corruption::BadData, part));
        }
        if name.is_dir && uncompressed != 0 {
            return Err(ContainerError::corrupted_in(Corruption::BadName, part));
        }
        // Заявленным размерам не верим (чтение считает фактически), но заявленное сверх
        // лимитов отвергается сразу, без распаковки.
        if uncompressed > limits.max_entry_size {
            return Err(ContainerError::limit_in(LimitKind::EntrySize, part));
        }
        if uncompressed > limits.ratio_threshold
            && uncompressed > compressed.saturating_mul(limits.max_ratio)
        {
            return Err(ContainerError::limit_in(LimitKind::CompressionRatio, part));
        }
        declared_total = declared_total.saturating_add(uncompressed);
        if declared_total > limits.max_total {
            return Err(ContainerError::limit(LimitKind::Total));
        }
        if is_structured(part) {
            declared_structured = declared_structured.saturating_add(uncompressed);
            if declared_structured > limits.max_structured_total {
                return Err(ContainerError::limit(LimitKind::StructuredTotal));
            }
        }
        if !keys.insert(name.key.clone()) {
            return Err(ContainerError::corrupted_in(
                Corruption::DuplicateName,
                part,
            ));
        }

        entries.push(RawEntry {
            name: name.name,
            key: name.key,
            is_dir: name.is_dir,
            method,
            flags,
            crc32: u32_at(h, 16),
            raw_name: raw_name.to_vec(),
            compressed_size: compressed,
            uncompressed_size: uncompressed,
            header_offset: offset,
            data_offset: 0,
        });
    }
    if p != dir.cd_end {
        return Err(bad());
    }
    Ok(entries)
}

/// Длина дескриптора данных, если он верен: допускаются формы с сигнатурой и без,
/// с 32- и 64-битными размерами (APPNOTE 4.3.9).
fn check_descriptor(d: &[u8], e: &RawEntry, crc: u32) -> bool {
    let (body, wide) = match d.len() {
        12 => (d, false),
        16 if has_sig(d, 0, SIG_DESCRIPTOR) => (&d[4..], false),
        20 => (d, true),
        24 if has_sig(d, 0, SIG_DESCRIPTOR) => (&d[4..], true),
        _ => return false,
    };
    let (c, u) = if wide {
        (u64_at(body, 4), u64_at(body, 12))
    } else {
        (u64::from(u32_at(body, 4)), u64::from(u32_at(body, 8)))
    };
    u32_at(body, 0) == crc && c == e.compressed_size && u == e.uncompressed_size
}

/// Разбирает структуру архива (ADR-0005 п. 3). Ничего не распаковывает.
pub(crate) fn scan(b: &[u8], limits: &Limits) -> Result<Vec<RawEntry>, ContainerError> {
    if b.len() as u64 > limits.max_file_size {
        return Err(ContainerError::limit(LimitKind::FileSize));
    }
    let dir = find_directory(b, limits)?;
    let mut entries = parse_central(b, &dir, limits)?;

    // Локальные заголовки по возрастанию смещения: каждый начинается ровно там, где кончилась
    // предыдущая запись, первый — с нуля, последняя запись кончается на начале каталога.
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by_key(|&i| entries.get(i).map_or(0, |e| e.header_offset));
    let mut expected: u64 = 0;
    for (k, &i) in order.iter().enumerate() {
        let next_start = order
            .get(k + 1)
            .and_then(|&j| entries.get(j))
            .map_or(dir.cd_offset, |e| e.header_offset);
        let Some(e) = entries.get_mut(i) else {
            return Err(corrupt(Corruption::BadCentralDirectory));
        };
        let part = e.name.clone();
        let (cflags, crc) = (e.flags, e.crc32);
        if e.header_offset != expected {
            let reason = if k == 0 && e.header_offset > expected {
                Corruption::DataBeforeFirstEntry
            } else {
                Corruption::OverlapOrGap
            };
            return Err(ContainerError::corrupted_in(reason, &part));
        }
        let h = slice(
            b,
            e.header_offset,
            LOCAL_LEN as u64,
            Corruption::BadLocalHeader,
        )?;
        if !has_sig(h, 0, SIG_LOCAL) {
            return Err(ContainerError::corrupted_in(
                Corruption::BadLocalHeader,
                &part,
            ));
        }
        let lflags = u16_at(h, 6);
        let lmethod = u16_at(h, 8);
        let lcrc = u32_at(h, 14);
        let mut lcompressed = u64::from(u32_at(h, 18));
        let mut luncompressed = u64::from(u32_at(h, 22));
        let lname_len = u64::from(u16_at(h, 26));
        let lextra_len = u64::from(u16_at(h, 28));
        let name_off = e.header_offset + LOCAL_LEN as u64;
        let lname = slice(b, name_off, lname_len, Corruption::BadLocalHeader)?;
        let lextra = slice(
            b,
            name_off + lname_len,
            lextra_len,
            Corruption::BadLocalHeader,
        )?;
        let cmethod = match e.method {
            RawMethod::Stored => 0,
            RawMethod::Deflated => 8,
        };
        let mismatch = || ContainerError::corrupted_in(Corruption::HeaderMismatch, &part);
        if lname != e.raw_name.as_slice()
            || (lflags & FLAGS_SIGNIFICANT) != (cflags & FLAGS_SIGNIFICANT)
            || lmethod != cmethod
        {
            return Err(mismatch());
        }
        parse_extra(
            lextra,
            Corruption::BadLocalHeader,
            Zip64Fields {
                uncompressed: &mut luncompressed,
                compressed: &mut lcompressed,
                offset: None,
                disk: None,
            },
        )
        .map_err(|_| ContainerError::corrupted_in(Corruption::BadLocalHeader, &part))?;
        let with_descriptor = cflags & FLAG_DESCRIPTOR != 0;
        // С дескриптором локальные CRC и размеры могут быть нулями (их сверяет дескриптор).
        let agree = |l: u64, c: u64| l == c || (with_descriptor && l == 0);
        if !agree(u64::from(lcrc), u64::from(crc))
            || !agree(lcompressed, e.compressed_size)
            || !agree(luncompressed, e.uncompressed_size)
        {
            return Err(mismatch());
        }

        e.data_offset = name_off + lname_len + lextra_len;
        let data_end = e
            .data_offset
            .checked_add(e.compressed_size)
            .filter(|&end| end <= next_start)
            .ok_or_else(|| ContainerError::corrupted_in(Corruption::OverlapOrGap, &part))?;
        expected = if with_descriptor {
            let d = slice(
                b,
                data_end,
                next_start - data_end,
                Corruption::BadDataDescriptor,
            )?;
            if !check_descriptor(d, e, crc) {
                return Err(ContainerError::corrupted_in(
                    Corruption::BadDataDescriptor,
                    &part,
                ));
            }
            next_start
        } else {
            data_end
        };
    }
    if expected != dir.cd_offset {
        let reason = if entries.is_empty() {
            Corruption::DataBeforeFirstEntry
        } else {
            Corruption::OverlapOrGap
        };
        return Err(corrupt(reason));
    }
    Ok(entries)
}
