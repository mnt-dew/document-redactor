//! Враждебные и испорченные ZIP-архивы (S1-07; SHELL-4; ADR-0005 п. 3–5).
//!
//! Все архивы синтетические: собираются здесь же байт за байтом (`Raw`), без файлов извне.
//! Приёмка S1-07: каждая атака даёт `limits_exceeded` или `corrupted` за ≤ 1 с; память
//! ограничена построением — буфер записи не растёт дальше заявленного размера + 64 КБ
//! (`container::read`), отказ по заголовкам — до распаковки.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write;
use std::time::{Duration, Instant};

use flate2::Compression;
use flate2::write::DeflateEncoder;
use rdk_model::container::{
    ContainerError, Corruption, LimitKind, Limits, Method, SafeZip, WriteEntry, write,
};

// ---------------------------------------------------------------- сборщик сырых архивов

fn crc32(data: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(data);
    c.sum()
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = DeflateEncoder::new(Vec::new(), Compression::new(6));
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

/// Запись сырого архива. Поля `local_*` и `offset` позволяют испортить отдельные места.
#[derive(Clone)]
struct RawEntry {
    name: Vec<u8>,
    method: u16,
    flags: u16,
    crc: u32,
    payload: Vec<u8>,
    csize: u64,
    usize: u64,
    local_name: Option<Vec<u8>>,
    local_method: Option<u16>,
    local_usize: Option<u32>,
    /// Флаги в локальном заголовке вместо флагов каталога.
    local_flags: Option<u16>,
    /// Extra-поля записи в центральном каталоге (после ZIP64, если он есть).
    cd_extra: Vec<u8>,
    /// Дескриптор данных после payload (для флага 3).
    descriptor: Option<Vec<u8>>,
    /// Смещение локального заголовка в каталоге вместо фактического.
    offset: Option<u64>,
}

fn stored(name: &str, content: &[u8]) -> RawEntry {
    RawEntry {
        name: name.as_bytes().to_vec(),
        method: 0,
        flags: 0,
        crc: crc32(content),
        payload: content.to_vec(),
        csize: content.len() as u64,
        usize: content.len() as u64,
        local_name: None,
        local_method: None,
        local_usize: None,
        local_flags: None,
        cd_extra: Vec::new(),
        descriptor: None,
        offset: None,
    }
}

fn deflated(name: &str, content: &[u8]) -> RawEntry {
    let payload = deflate(content);
    RawEntry {
        csize: payload.len() as u64,
        payload,
        method: 8,
        ..stored(name, content)
    }
}

#[derive(Clone, Default)]
struct Raw {
    prefix: Vec<u8>,
    entries: Vec<RawEntry>,
    /// Байты между записями (после i-й записи).
    gap_after: Option<(usize, Vec<u8>)>,
    comment: Vec<u8>,
    zip64: bool,
    /// Число записей в EOCD вместо фактического.
    eocd_entries: Option<u64>,
    /// Поправка к размеру каталога в EOCD (ZIP64 EOCD при `zip64`).
    cd_size_delta: i64,
    /// Сырой хвост ZIP64 EOCD вместо размера 44 (расширяемые данные), если задан.
    zip64_rec_size: Option<u64>,
}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_le_bytes());
}

impl Raw {
    fn new(entries: Vec<RawEntry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    fn build(&self) -> Vec<u8> {
        let m32 = |x: u64| if self.zip64 { u32::MAX } else { x as u32 };
        let mut out = self.prefix.clone();
        let mut offsets = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            offsets.push(out.len() as u64);
            let name = e.local_name.as_ref().unwrap_or(&e.name);
            let desc = e.flags & 8 != 0;
            out.extend_from_slice(b"PK\x03\x04");
            put16(&mut out, if self.zip64 { 45 } else { 20 });
            put16(&mut out, e.local_flags.unwrap_or(e.flags));
            put16(&mut out, e.local_method.unwrap_or(e.method));
            put16(&mut out, 0);
            put16(&mut out, 0x21);
            put32(&mut out, if desc { 0 } else { e.crc });
            put32(&mut out, if desc { 0 } else { m32(e.csize) });
            put32(
                &mut out,
                e.local_usize.unwrap_or(if desc { 0 } else { m32(e.usize) }),
            );
            put16(&mut out, name.len() as u16);
            put16(&mut out, if self.zip64 { 20 } else { 0 });
            out.extend_from_slice(name);
            if self.zip64 {
                put16(&mut out, 1);
                put16(&mut out, 16);
                put64(&mut out, if desc { 0 } else { e.usize });
                put64(&mut out, if desc { 0 } else { e.csize });
            }
            out.extend_from_slice(&e.payload);
            if let Some(d) = &e.descriptor {
                out.extend_from_slice(d);
            }
            if let Some((k, gap)) = &self.gap_after
                && *k == i
            {
                out.extend_from_slice(gap);
            }
        }
        let cd_offset = out.len() as u64;
        for (e, &off) in self.entries.iter().zip(&offsets) {
            let off = e.offset.unwrap_or(off);
            out.extend_from_slice(b"PK\x01\x02");
            put16(&mut out, 0x031E);
            put16(&mut out, if self.zip64 { 45 } else { 20 });
            put16(&mut out, e.flags);
            put16(&mut out, e.method);
            put16(&mut out, 0);
            put16(&mut out, 0x21);
            put32(&mut out, e.crc);
            put32(&mut out, m32(e.csize));
            put32(&mut out, m32(e.usize));
            put16(&mut out, e.name.len() as u16);
            put16(
                &mut out,
                (if self.zip64 { 28 } else { 0 }) + e.cd_extra.len() as u16,
            );
            put16(&mut out, 0);
            put16(&mut out, 0);
            put16(&mut out, 0);
            put32(&mut out, 0);
            put32(&mut out, m32(off));
            out.extend_from_slice(&e.name);
            if self.zip64 {
                put16(&mut out, 1);
                put16(&mut out, 24);
                put64(&mut out, e.usize);
                put64(&mut out, e.csize);
                put64(&mut out, off);
            }
            out.extend_from_slice(&e.cd_extra);
        }
        let cd_size = (out.len() as u64 - cd_offset).wrapping_add_signed(self.cd_size_delta);
        let n = self.eocd_entries.unwrap_or(self.entries.len() as u64);
        if self.zip64 {
            let z_off = out.len() as u64;
            out.extend_from_slice(b"PK\x06\x06");
            put64(&mut out, self.zip64_rec_size.unwrap_or(44));
            put16(&mut out, 45);
            put16(&mut out, 45);
            put32(&mut out, 0);
            put32(&mut out, 0);
            put64(&mut out, n);
            put64(&mut out, n);
            put64(&mut out, cd_size);
            put64(&mut out, cd_offset);
            if let Some(sz) = self.zip64_rec_size {
                out.extend(std::iter::repeat_n(0u8, sz.saturating_sub(44) as usize));
            }
            out.extend_from_slice(b"PK\x06\x07");
            put32(&mut out, 0);
            put64(&mut out, z_off);
            put32(&mut out, 1);
        }
        out.extend_from_slice(b"PK\x05\x06");
        put16(&mut out, 0);
        put16(&mut out, 0);
        let n16 = if self.zip64 { u16::MAX } else { n as u16 };
        put16(&mut out, n16);
        put16(&mut out, n16);
        put32(&mut out, m32(cd_size));
        put32(&mut out, m32(cd_offset));
        put16(&mut out, self.comment.len() as u16);
        out.extend_from_slice(&self.comment);
        out
    }
}

// ---------------------------------------------------------------- проверки

const BUDGET: Duration = Duration::from_secs(1);

/// Открывает и читает все записи; возвращает первую ошибку. Проверяет время (≤ 1 с).
fn open_and_read_all(bytes: &[u8], limits: &Limits) -> Result<Vec<Vec<u8>>, ContainerError> {
    let t = Instant::now();
    let r = (|| {
        let mut z = SafeZip::open(bytes, limits)?;
        let names: Vec<String> = z.entries().map(|e| e.name).collect();
        names.iter().map(|n| z.read(n)).collect()
    })();
    assert!(t.elapsed() <= BUDGET, "дольше 1 с: {:?}", t.elapsed());
    r
}

fn expect_corrupted(bytes: &[u8], reason: Corruption) {
    match open_and_read_all(bytes, &Limits::default()) {
        Err(ContainerError::Corrupted { reason: r, .. }) => assert_eq!(r, reason),
        other => panic!("ожидалось Corrupted({reason:?}), получено {other:?}"),
    }
}

fn expect_limit(bytes: &[u8], limits: &Limits, kind: LimitKind) {
    match open_and_read_all(bytes, limits) {
        Err(e @ ContainerError::LimitsExceeded { .. }) => {
            assert_eq!(e.code(), "limits_exceeded");
            let ContainerError::LimitsExceeded { limit, .. } = e else {
                unreachable!()
            };
            assert_eq!(limit, kind);
        }
        other => panic!("ожидалось LimitsExceeded({kind:?}), получено {other:?}"),
    }
}

fn sample() -> Vec<RawEntry> {
    vec![
        stored("mimetype", b"application/vnd.redakcia.rdk+zip"),
        deflated(
            "document.json",
            br#"{"formatVersion":1,"text":"Hello, world"}"#,
        ),
        deflated("word/document.xml", &b"<w:p/>".repeat(100)),
    ]
}

// ---------------------------------------------------------------- корректные архивы

#[test]
fn raw_builder_sanity() {
    let data = open_and_read_all(&Raw::new(sample()).build(), &Limits::default()).unwrap();
    assert_eq!(data[0], b"application/vnd.redakcia.rdk+zip");
    assert_eq!(data[2].len(), 600);
}

#[test]
fn empty_archive() {
    assert!(
        open_and_read_all(&Raw::default().build(), &Limits::default())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn zip64_within_limits_is_accepted() {
    let raw = Raw {
        zip64: true,
        ..Raw::new(sample())
    };
    let data = open_and_read_all(&raw.build(), &Limits::default()).unwrap();
    assert_eq!(data[1], br#"{"formatVersion":1,"text":"Hello, world"}"#);
}

#[test]
fn data_descriptor_forms_are_accepted() {
    let content = b"<Types/>".repeat(10);
    let base = deflated("[Content_Types].xml", &content);
    let (crc, c, u) = (base.crc, base.csize as u32, base.usize as u32);
    let mut with_sig = b"PK\x07\x08".to_vec();
    let mut no_sig = Vec::new();
    for v in [&mut with_sig, &mut no_sig] {
        put32(v, crc);
        put32(v, c);
        put32(v, u);
    }
    for d in [with_sig, no_sig] {
        let e = RawEntry {
            flags: 8,
            descriptor: Some(d),
            ..base.clone()
        };
        let data = open_and_read_all(&Raw::new(vec![e]).build(), &Limits::default()).unwrap();
        assert_eq!(data[0], content);
    }
}

#[test]
fn lookup_is_case_insensitive() {
    let bytes = Raw::new(sample()).build();
    let mut z = SafeZip::open(&bytes, &Limits::default()).unwrap();
    assert!(z.contains("WORD/Document.XML"));
    assert_eq!(
        z.actual_name("Word/document.xml"),
        Some("word/document.xml")
    );
    assert_eq!(
        z.read("MimeType").unwrap(),
        b"application/vnd.redakcia.rdk+zip"
    );
    let missing = z.read("styles.json").unwrap_err();
    assert_eq!(missing.code(), "corrupted");
    assert!(matches!(
        missing,
        ContainerError::Corrupted {
            reason: Corruption::MissingPart,
            ..
        }
    ));
}

// ---------------------------------------------------------------- ZIP-бомбы

/// Поток deflate из `blocks` одинаковых блоков по 1 МБ нулей (без финального бита) и пустого
/// финального блока: сжато ~1 КБ на блок, распаковывается в `blocks` МБ. Собирается быстро.
fn zero_bomb(blocks: usize) -> Vec<u8> {
    use flate2::{Compress, FlushCompress};
    let zeros = vec![0u8; 1 << 20];
    let mut c = Compress::new(Compression::new(9), false);
    let mut block = Vec::with_capacity(16 * 1024);
    c.compress_vec(&zeros, &mut block, FlushCompress::Sync)
        .unwrap();
    assert!(c.total_in() == zeros.len() as u64, "блок сжат не целиком");
    let mut out = Vec::with_capacity(block.len() * blocks + 2);
    for _ in 0..blocks {
        out.extend_from_slice(&block);
    }
    // Финальный блок с фиксированными кодами: BFINAL=1, BTYPE=01, сразу конец блока.
    out.extend_from_slice(&[0x03, 0x00]);
    out
}

fn bomb_entry(blocks: usize, declared: u64) -> RawEntry {
    let payload = zero_bomb(blocks);
    RawEntry {
        method: 8,
        csize: payload.len() as u64,
        payload,
        usize: declared,
        crc: 0,
        ..stored("word/document.xml", b"")
    }
}

#[test]
fn bomb_honest_header_rejected_before_inflate() {
    // 1 ГБ нулей, заявлено честно: отказ по заявленному размеру записи.
    let bytes = Raw::new(vec![bomb_entry(1024, 1 << 30)]).build();
    expect_limit(&bytes, &Limits::default(), LimitKind::EntrySize);
}

#[test]
fn bomb_high_ratio_rejected_before_inflate() {
    // 32 МБ нулей (в пределах размера записи), коэффициент ~1000.
    let bytes = Raw::new(vec![bomb_entry(32, 32 << 20)]).build();
    expect_limit(&bytes, &Limits::default(), LimitKind::CompressionRatio);
}

#[test]
fn bomb_false_small_size_is_counted_actually() {
    // 1 ГБ нулей, заявлено 1 КБ: распаковка обрывается сразу за заявленным размером.
    let bytes = Raw::new(vec![bomb_entry(1024, 1024)]).build();
    expect_corrupted(&bytes, Corruption::BadData);
}

#[test]
fn many_entries_sum_over_total() {
    // 5 записей по 60 МБ при лимите суммы 256 МБ: отказ по сумме заявленного.
    let entries = (0..5)
        .map(|i| RawEntry {
            name: format!("assets/{i}.bin").into_bytes(),
            ..bomb_entry(60, 60 << 20)
        })
        .collect();
    let limits = Limits {
        max_ratio: 10_000,
        ..Limits::default()
    };
    expect_limit(&Raw::new(entries).build(), &limits, LimitKind::Total);
}

#[test]
fn structured_total_limit() {
    let entries = vec![
        stored("a.xml", &[b'x'; 600]),
        stored("b.json", &[b'y'; 600]),
        stored("c.png", &[b'z'; 600]),
    ];
    let limits = Limits {
        max_structured_total: 1000,
        ..Limits::default()
    };
    expect_limit(
        &Raw::new(entries.clone()).build(),
        &limits,
        LimitKind::StructuredTotal,
    );
    // Изображения в сумму XML/JSON не входят.
    let ok = vec![entries[0].clone(), entries[2].clone()];
    assert!(open_and_read_all(&Raw::new(ok).build(), &limits).is_ok());
}

#[test]
fn nested_zip_is_not_unpacked() {
    // Вложенный архив с бомбой — просто байты записи: рекурсивной распаковки нет.
    let inner = Raw::new(vec![bomb_entry(1024, 1 << 30)]).build();
    let bytes = Raw::new(vec![stored("assets/inner.zip", &inner)]).build();
    let mut z = SafeZip::open(&bytes, &Limits::default()).unwrap();
    assert_eq!(z.read("assets/inner.zip").unwrap(), inner);
    assert_eq!(z.total_read(), inner.len() as u64);
}

#[test]
fn hundred_thousand_entries() {
    let entries: Vec<RawEntry> = (0..100_000).map(|i| stored(&format!("{i}"), b"")).collect();
    let raw = Raw {
        zip64: true,
        ..Raw::new(entries)
    };
    let bytes = raw.build();
    let limits = Limits {
        max_file_size: u64::MAX,
        ..Limits::default()
    };
    expect_limit(&bytes, &limits, LimitKind::Entries);
}

#[test]
fn false_entry_count_in_eocd() {
    // EOCD занижает число записей: каталог не сходится по длине.
    let raw = Raw {
        eocd_entries: Some(2),
        ..Raw::new(sample())
    };
    expect_corrupted(&raw.build(), Corruption::BadCentralDirectory);
}

// ---------------------------------------------------------------- структура

#[test]
fn path_traversal_and_absolute_names() {
    for name in [
        "../evil.xml",
        "word/../../evil.xml",
        "/etc/passwd",
        "C:/Windows/evil.dll",
        "..\\..\\evil",
        "word\\document.xml",
        "a//b",
        "./a",
    ] {
        let bytes = Raw::new(vec![stored(name, b"x")]).build();
        expect_corrupted(&bytes, Corruption::BadName);
    }
    let mut bad_utf8 = stored("x", b"x");
    bad_utf8.name = vec![0xC0, 0xAF, b'.', b'.'];
    expect_corrupted(&Raw::new(vec![bad_utf8]).build(), Corruption::BadName);
}

#[test]
fn duplicate_names_including_case() {
    for second in ["word/document.xml", "Word/Document.XML"] {
        let bytes = Raw::new(vec![
            stored("word/document.xml", b"a"),
            stored(second, b"b"),
        ])
        .build();
        expect_corrupted(&bytes, Corruption::DuplicateName);
    }
}

#[test]
fn local_header_mismatch() {
    let mut a = sample();
    a[1].local_name = Some(b"document.jsoN".to_vec());
    expect_corrupted(&Raw::new(a).build(), Corruption::HeaderMismatch);

    let mut b = sample();
    b[0].local_method = Some(8);
    expect_corrupted(&Raw::new(b).build(), Corruption::HeaderMismatch);

    let mut c = sample();
    c[2].local_usize = Some(1);
    expect_corrupted(&Raw::new(c).build(), Corruption::HeaderMismatch);
}

#[test]
fn data_before_first_entry() {
    // Самораспаковывающийся архив: смещения честно учитывают префикс.
    let raw = Raw {
        prefix: b"MZ\x90\x00 stub".to_vec(),
        ..Raw::new(sample())
    };
    expect_corrupted(&raw.build(), Corruption::DataBeforeFirstEntry);
}

#[test]
fn hidden_data_between_entries() {
    let raw = Raw {
        gap_after: Some((0, b"hidden".to_vec())),
        ..Raw::new(sample())
    };
    expect_corrupted(&raw.build(), Corruption::OverlapOrGap);
}

#[test]
fn overlapping_entries() {
    // Две записи каталога указывают на один локальный заголовок.
    let mut entries = sample();
    let mut twin = entries[0].clone();
    twin.name = b"twin".to_vec();
    twin.local_name = Some(b"mimetype".to_vec());
    twin.offset = Some(0);
    twin.payload.clear();
    entries.push(twin);
    let bytes = Raw::new(entries).build();
    assert!(matches!(
        open_and_read_all(&bytes, &Limits::default()),
        Err(ContainerError::Corrupted {
            reason: Corruption::OverlapOrGap | Corruption::HeaderMismatch,
            ..
        })
    ));
}

#[test]
fn extra_eocd_in_comment() {
    let mut comment = b"note ".to_vec();
    comment.extend_from_slice(b"PK\x05\x06");
    comment.extend_from_slice(&[0; 18]);
    // Фальшивая EOCD ровно в конце файла: читатель, ищущий с конца, выберет её; настоящий
    // каталог при этом не сходится по размеру.
    let raw = Raw {
        comment: comment.clone(),
        ..Raw::new(sample())
    };
    expect_corrupted(&raw.build(), Corruption::BadCentralDirectory);
    // Фальшивая EOCD не в самом конце: выбрана настоящая, сигнатура найдена в комментарии.
    comment.push(b'x');
    let raw = Raw {
        comment,
        ..Raw::new(sample())
    };
    expect_corrupted(&raw.build(), Corruption::MultipleEndOfCentralDirectory);
}

#[test]
fn central_signature_in_comment() {
    let raw = Raw {
        comment: b"xxPK\x01\x02yy".to_vec(),
        ..Raw::new(sample())
    };
    expect_corrupted(&raw.build(), Corruption::MultipleEndOfCentralDirectory);
}

#[test]
fn plain_comment_is_allowed() {
    let raw = Raw {
        comment: "Комментарий архива".as_bytes().to_vec(),
        ..Raw::new(sample())
    };
    assert!(open_and_read_all(&raw.build(), &Limits::default()).is_ok());
}

#[test]
fn two_archives_concatenated() {
    // Полиглот: второй архив дописан к первому — его EOCD последняя, смещения не сходятся.
    let mut bytes = Raw::new(sample()).build();
    bytes.extend_from_slice(&Raw::new(vec![stored("evil.xml", b"x")]).build());
    let e = open_and_read_all(&bytes, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), "corrupted");
}

#[test]
fn encrypted_and_unknown_methods() {
    let mut enc = sample();
    enc[1].flags = 1;
    expect_corrupted(&Raw::new(enc).build(), Corruption::Encrypted);

    let mut strong = sample();
    strong[1].flags = 1 << 6;
    expect_corrupted(&Raw::new(strong).build(), Corruption::Encrypted);

    for method in [12u16, 14, 93, 95, 99, 9] {
        let mut m = sample();
        m[1].method = method;
        expect_corrupted(&Raw::new(m).build(), Corruption::UnsupportedMethod);
    }
}

#[test]
fn crc_mismatch() {
    let mut e = sample();
    e[2].crc ^= 1;
    expect_corrupted(&Raw::new(e).build(), Corruption::BadData);
}

#[test]
fn bad_data_descriptor() {
    let mut e = deflated("a.xml", b"<a/>");
    e.flags = 8;
    e.descriptor = Some(vec![0; 12]);
    expect_corrupted(&Raw::new(vec![e]).build(), Corruption::BadDataDescriptor);
}

#[test]
fn stored_size_mismatch() {
    let mut e = stored("a.xml", b"abc");
    e.usize = 4;
    expect_corrupted(&Raw::new(vec![e]).build(), Corruption::BadData);
}

#[test]
fn limits_file_entries_name() {
    let bytes = Raw::new(sample()).build();
    expect_limit(
        &bytes,
        &Limits {
            max_file_size: 100,
            ..Limits::default()
        },
        LimitKind::FileSize,
    );
    expect_limit(
        &bytes,
        &Limits {
            max_entries: 2,
            ..Limits::default()
        },
        LimitKind::Entries,
    );
    expect_limit(
        &bytes,
        &Limits {
            max_name_len: 10,
            ..Limits::default()
        },
        LimitKind::NameLength,
    );
    expect_limit(
        &bytes,
        &Limits {
            max_entry_size: 100,
            ..Limits::default()
        },
        LimitKind::EntrySize,
    );
}

#[test]
fn not_a_zip() {
    for bytes in [
        &b""[..],
        b"PK",
        b"%PDF-1.7 ...",
        &[0xD0, 0xCF, 0x11, 0xE0, 0, 0, 0, 0],
    ] {
        expect_corrupted(bytes, Corruption::NoEndOfCentralDirectory);
    }
}

/// Простой детерминированный генератор (LCG) для порчи байтов.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

#[test]
fn truncated_and_mutated_never_panic() {
    let good = Raw {
        zip64: true,
        ..Raw::new(sample())
    }
    .build();
    let plain = Raw::new(sample()).build();
    for base in [&good, &plain] {
        for len in 0..base.len() {
            let _ = open_and_read_all(&base[..len], &Limits::default());
        }
        let mut rng = Lcg(0x5EED);
        for _ in 0..3000 {
            let mut m = base.clone();
            for _ in 0..1 + rng.next() % 4 {
                let i = (rng.next() as usize) % m.len();
                m[i] = rng.next() as u8;
            }
            let _ = open_and_read_all(&m, &Limits::default());
        }
    }
}

// ---------------------------------------------------------------- запись

#[test]
fn written_archive_passes_strict_reader() {
    let big = b"<w:p><w:r><w:t>text</w:t></w:r></w:p>".repeat(20_000);
    let entries = [
        WriteEntry {
            name: "mimetype",
            data: b"application/vnd.redakcia.rdk+zip",
            method: Method::Stored,
        },
        WriteEntry {
            name: "word/document.xml",
            data: &big,
            method: Method::Deflated,
        },
    ];
    let bytes = write(&entries, &Limits::default()).unwrap();
    let data = open_and_read_all(&bytes, &Limits::default()).unwrap();
    assert_eq!(data[1], big);
}

#[test]
fn write_falls_back_to_stored_for_extreme_ratio() {
    // 3 МБ нулей сжимаются в ~3 КБ (коэффициент > 200): пишется без сжатия, файл открывается.
    let zeros = vec![0u8; 3 << 20];
    let entries = [WriteEntry {
        name: "assets/blank.bmp",
        data: &zeros,
        method: Method::Deflated,
    }];
    let bytes = write(&entries, &Limits::default()).unwrap();
    let z = SafeZip::open(&bytes, &Limits::default()).unwrap();
    let info: Vec<_> = z.entries().collect();
    assert!(!info[0].deflated);
    assert_eq!(info[0].compressed_size, 3 << 20);
}

// ---------------------------------------------------------------- исправления по ревью S1-07

#[test]
fn false_cd_size_in_eocd() {
    // Размер каталога в EOCD завышен или занижен — в обычном и в ZIP64-архиве.
    for zip64 in [false, true] {
        for delta in [-10i64, -1, 1, 10, 1 << 20] {
            let raw = Raw {
                zip64,
                cd_size_delta: delta,
                ..Raw::new(sample())
            };
            expect_corrupted(&raw.build(), Corruption::BadCentralDirectory);
        }
    }
}

#[test]
fn zip64_eocd_with_extensible_data_is_rejected() {
    let raw = Raw {
        zip64: true,
        zip64_rec_size: Some(52),
        ..Raw::new(sample())
    };
    expect_corrupted(&raw.build(), Corruption::BadZip64);
}

#[test]
fn structured_budget_does_not_depend_on_name() {
    // Две части по 600 байт под «безобидным» расширением, лимит XML/JSON — 1000.
    let entries = vec![
        stored("word/doc.dat", &[b'x'; 600]),
        stored("word/doc2.dat", &[b'y'; 600]),
    ];
    let limits = Limits {
        max_structured_total: 1000,
        ..Limits::default()
    };
    let bytes = Raw::new(entries).build();
    // Через `read` (произвольные данные) бюджет не расходуется.
    let mut z = SafeZip::open(&bytes, &limits).unwrap();
    assert!(z.read("word/doc.dat").is_ok());
    assert!(z.read("word/doc2.dat").is_ok());
    // Через `read_structured` — расходуется всегда.
    let mut z = SafeZip::open(&bytes, &limits).unwrap();
    assert_eq!(z.read_structured("word/doc.dat").unwrap().len(), 600);
    assert!(matches!(
        z.read_structured("word/doc2.dat"),
        Err(ContainerError::LimitsExceeded {
            limit: LimitKind::StructuredTotal,
            ..
        })
    ));
    // Смешанное чтение: `read` с расширением .xml тоже считается (консервативная проверка).
    let bytes = Raw::new(vec![
        stored("a.dat", &[b'x'; 600]),
        stored("b.xml", &[b'y'; 600]),
    ])
    .build();
    let mut z = SafeZip::open(&bytes, &limits).unwrap();
    assert!(z.read_structured("a.dat").is_ok());
    assert!(matches!(
        z.read("b.xml"),
        Err(ContainerError::LimitsExceeded {
            limit: LimitKind::StructuredTotal,
            ..
        })
    ));
}

#[test]
fn read_structured_missing_part() {
    let bytes = Raw::new(sample()).build();
    let mut z = SafeZip::open(&bytes, &Limits::default()).unwrap();
    assert!(matches!(
        z.read_structured("nope.xml"),
        Err(ContainerError::Corrupted {
            reason: Corruption::MissingPart,
            ..
        })
    ));
}

#[test]
fn repeated_reads_count_against_total() {
    let bytes = Raw::new(vec![stored("assets/a.bin", &[7u8; 600])]).build();
    let limits = Limits {
        max_total: 1000,
        ..Limits::default()
    };
    let mut z = SafeZip::open(&bytes, &limits).unwrap();
    assert!(z.read("assets/a.bin").is_ok());
    assert_eq!(z.total_read(), 600);
    assert!(matches!(
        z.read("assets/a.bin"),
        Err(ContainerError::LimitsExceeded {
            limit: LimitKind::Total,
            ..
        })
    ));
}

#[test]
fn masked_headers_flag_is_rejected() {
    let mut e = sample();
    e[1].flags = 1 << 13;
    expect_corrupted(&Raw::new(e).build(), Corruption::Encrypted);
}

#[test]
fn eocd_signatures_in_name_and_extra() {
    let mut in_name = sample();
    in_name[1].name = b"xPK\x05\x06y".to_vec();
    expect_corrupted(
        &Raw::new(in_name).build(),
        Corruption::MultipleEndOfCentralDirectory,
    );
    for sig in [b"PK\x05\x06", b"PK\x06\x06", b"PK\x06\x07"] {
        let mut in_extra = sample();
        let mut extra = vec![0xFE, 0xCA, 4, 0];
        extra.extend_from_slice(sig);
        in_extra[1].cd_extra = extra;
        expect_corrupted(
            &Raw::new(in_extra).build(),
            Corruption::MultipleEndOfCentralDirectory,
        );
    }
}

#[test]
fn harmless_central_extra_is_accepted() {
    // Посторонний extra-блок без сигнатур; в фиксированных полях сигнатуры не ищутся.
    let mut e = sample();
    e[1].cd_extra = vec![0xFE, 0xCA, 2, 0, 1, 2];
    e[0].crc = u32::from_le_bytes(*b"PK\x05\x06");
    let bytes = Raw::new(e).build();
    // CRC изменён нарочно: открытие проходит, чтение даёт BadData, но не EOCD-ошибку.
    assert!(SafeZip::open(&bytes, &Limits::default()).is_ok());
    expect_corrupted(&bytes, Corruption::BadData);
    let mut ok = sample();
    ok[1].cd_extra = vec![0xFE, 0xCA, 2, 0, 1, 2];
    assert!(open_and_read_all(&Raw::new(ok).build(), &Limits::default()).is_ok());
}

#[test]
fn garbage_after_deflate_stream() {
    let mut e = deflated("word/document.xml", &b"<w:p/>".repeat(50));
    e.payload.extend_from_slice(b"JUNK-AFTER-STREAM");
    e.csize = e.payload.len() as u64;
    expect_corrupted(&Raw::new(vec![e]).build(), Corruption::BadData);

    // Усечённый поток deflate.
    let mut t = deflated("word/document.xml", &b"<w:p/>".repeat(50));
    t.payload.truncate(t.payload.len() - 3);
    t.csize = t.payload.len() as u64;
    expect_corrupted(&Raw::new(vec![t]).build(), Corruption::BadData);
}

#[test]
fn zip64_values_over_limits() {
    // Огромный распакованный размер в ZIP64-extra.
    let mut e = sample();
    e[1].usize = 1 << 40;
    let raw = Raw {
        zip64: true,
        ..Raw::new(e)
    };
    expect_limit(&raw.build(), &Limits::default(), LimitKind::EntrySize);

    // Огромный сжатый размер.
    let mut c = sample();
    c[1].csize = 1 << 40;
    let raw = Raw {
        zip64: true,
        ..Raw::new(c)
    };
    expect_corrupted_any(&raw.build());

    // Огромное смещение локального заголовка в ZIP64-extra.
    for off in [1u64 << 40, 1 << 63, u64::MAX - 1, u64::from(u32::MAX)] {
        let mut o = sample();
        o[2].offset = Some(off);
        let raw = Raw {
            zip64: true,
            ..Raw::new(o)
        };
        expect_corrupted_any(&raw.build());
    }

    // Огромное число записей в ZIP64 EOCD.
    let raw = Raw {
        zip64: true,
        eocd_entries: Some(1 << 40),
        ..Raw::new(sample())
    };
    expect_limit(&raw.build(), &Limits::default(), LimitKind::Entries);
}

fn expect_corrupted_any(bytes: &[u8]) {
    match open_and_read_all(bytes, &Limits::default()) {
        Err(ContainerError::Corrupted { .. } | ContainerError::LimitsExceeded { .. }) => {}
        other => panic!("ожидалась ошибка контейнера, получено {other:?}"),
    }
}

#[test]
fn local_flags_only_significant_bits_compared() {
    // Биты 1–2 (уровень сжатия) и 11 (UTF-8) в локальном заголовке могут отличаться.
    for lf in [0b110u16, 1 << 11, 0b110 | (1 << 11)] {
        let mut e = sample();
        e[1].local_flags = Some(lf);
        assert!(
            open_and_read_all(&Raw::new(e).build(), &Limits::default()).is_ok(),
            "{lf:#b}"
        );
    }
    // Значимый бит (дескриптор данных, 3) — расхождение недопустимо.
    let mut e = sample();
    e[1].local_flags = Some(1 << 3);
    expect_corrupted(&Raw::new(e).build(), Corruption::HeaderMismatch);
}

#[test]
fn windows_device_and_invisible_names_in_archive() {
    for name in ["word/NUL.xml", "con", "word/a.", "a\u{202E}b.xml", "a?.xml"] {
        let bytes = Raw::new(vec![stored(name, b"x")]).build();
        expect_corrupted(&bytes, Corruption::BadName);
    }
}

#[test]
fn golden_docx_container_opens() {
    // Реальный эталон (обезличенный): все части проходят проверку имён и читаются.
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/dkp-zdanie-ds1/before.docx"
    );
    let bytes = std::fs::read(path).unwrap();
    let mut z = SafeZip::open(&bytes, &Limits::default()).unwrap();
    let names: Vec<(String, bool)> = z.entries().map(|e| (e.name, e.is_dir)).collect();
    assert!(names.iter().any(|(n, _)| n == "word/document.xml"));
    for (n, is_dir) in names {
        if !is_dir {
            z.read_structured(&n).unwrap();
        }
    }
}
