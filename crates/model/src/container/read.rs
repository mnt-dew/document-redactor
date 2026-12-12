//! Чтение контейнера с лимитами (ADR-0005 п. 3–5).
//!
//! Бюджет памяти: вход уже в памяти (≤ `max_file_size`, читает `rdk-storage::file::read_limited`),
//! одна читаемая запись — не больше `max_entry_size` (буфер не растёт дальше заявленного размера
//! записи плюс один блок 64 КБ), сумма прочитанного — не больше `max_total`.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use super::error::{ContainerError, Corruption, LimitKind};
use super::limits::{Limits, is_structured};
use super::name::name_key;
use super::scan::{RawEntry, RawMethod, scan};

/// Блок чтения распакованных данных.
const CHUNK: usize = 64 * 1024;

/// Сведения о записи (по центральному каталогу, после проверки структуры).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryInfo {
    /// Имя записи как в архиве.
    pub name: String,
    /// Запись каталога (`…/`), данных не содержит.
    pub is_dir: bool,
    /// Сжата ли запись (deflate), иначе — stored.
    pub deflated: bool,
    /// Сжатый размер, байт.
    pub compressed_size: u64,
    /// Заявленный распакованный размер, байт (при чтении сверяется с фактическим).
    pub declared_size: u64,
}

/// Открытый недоверенный ZIP-архив (ADR-0005 п. 3).
pub struct SafeZip<'a> {
    archive: zip::ZipArchive<Cursor<&'a [u8]>>,
    entries: Vec<RawEntry>,
    by_key: BTreeMap<String, usize>,
    limits: Limits,
    /// Сколько распаковано всего.
    total: u64,
    /// Сколько распаковано XML/JSON-частей.
    structured: u64,
}

impl std::fmt::Debug for SafeZip<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SafeZip")
            .field("entries", &self.entries.len())
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

impl<'a> SafeZip<'a> {
    /// Проверяет структуру архива (без распаковки) и открывает его.
    ///
    /// # Errors
    /// `LimitsExceeded` — файл, число записей, заявленные размеры или коэффициент сжатия сверх
    /// `limits`; `Corrupted` — нарушение структуры (ADR-0005 п. 3).
    pub fn open(bytes: &'a [u8], limits: &Limits) -> Result<Self, ContainerError> {
        let entries = scan(bytes, limits)?;
        let bad = || ContainerError::corrupted(Corruption::BadCentralDirectory);
        let archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| bad())?;
        // Разбор `zip` должен совпасть с собственным: иначе распаковали бы не то, что проверили.
        if archive.len() != entries.len() {
            return Err(bad());
        }
        for (i, e) in entries.iter().enumerate() {
            let z = archive.by_index_data(i).map_err(|_| bad())?;
            if z.name_raw() != e.raw_name.as_slice()
                || z.header_start() != e.header_offset
                || z.compressed_size() != e.compressed_size
                || z.size() != e.uncompressed_size
            {
                return Err(bad());
            }
        }
        let by_key = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.key.clone(), i))
            .collect();
        Ok(Self {
            archive,
            entries,
            by_key,
            limits: limits.clone(),
            total: 0,
            structured: 0,
        })
    }

    /// Записи в порядке центрального каталога.
    pub fn entries(&self) -> impl Iterator<Item = EntryInfo> + '_ {
        self.entries.iter().map(|e| EntryInfo {
            name: e.name.clone(),
            is_dir: e.is_dir,
            deflated: e.method == RawMethod::Deflated,
            compressed_size: e.compressed_size,
            declared_size: e.uncompressed_size,
        })
    }

    /// Есть ли запись с таким именем (без учёта регистра).
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.by_key.contains_key(&name_key(name))
    }

    /// Имя записи как в архиве для имени без учёта регистра.
    #[must_use]
    pub fn actual_name(&self, name: &str) -> Option<&str> {
        let i = *self.by_key.get(&name_key(name))?;
        self.entries.get(i).map(|e| e.name.as_str())
    }

    /// Сколько байт распаковано с момента открытия.
    #[must_use]
    pub fn total_read(&self) -> u64 {
        self.total
    }

    /// Распаковывает запись (имя — без учёта регистра), считая байты фактически.
    ///
    /// # Errors
    /// `Corrupted(MissingPart)` — записи нет; `LimitsExceeded` — превышен лимит записи, суммы
    /// или коэффициента сжатия; `Corrupted(BadData)` — поток повреждён, размер или CRC не
    /// совпадают с заявленными.
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, ContainerError> {
        let Some(&i) = self.by_key.get(&name_key(name)) else {
            return Err(ContainerError::corrupted_in(Corruption::MissingPart, name));
        };
        self.read_index(i)
    }

    fn read_index(&mut self, i: usize) -> Result<Vec<u8>, ContainerError> {
        let e = self
            .entries
            .get(i)
            .ok_or_else(|| ContainerError::corrupted(Corruption::BadCentralDirectory))?;
        let part = e.name.as_str();
        let bad = || ContainerError::corrupted_in(Corruption::BadData, part);
        let structured = is_structured(part);
        let l = &self.limits;
        let declared = e.uncompressed_size;
        let cap = usize::try_from(declared.min(l.max_entry_size)).map_err(|_| bad())?;
        let mut out = Vec::with_capacity(cap);

        let mut file = self.archive.by_index(i).map_err(|_| bad())?;
        if file.data_start() != Some(e.data_offset) {
            return Err(bad());
        }
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = file.read(&mut buf).map_err(|_| bad())?;
            if n == 0 {
                break;
            }
            let got = (out.len() + n) as u64;
            // Фактически распаковано больше заявленного — заголовок лжёт; дальше не читаем.
            if got > declared {
                return Err(bad());
            }
            if got > l.max_entry_size {
                return Err(ContainerError::limit_in(LimitKind::EntrySize, part));
            }
            if self.total.saturating_add(got) > l.max_total {
                return Err(ContainerError::limit_in(LimitKind::Total, part));
            }
            if structured && self.structured.saturating_add(got) > l.max_structured_total {
                return Err(ContainerError::limit_in(LimitKind::StructuredTotal, part));
            }
            if got > l.ratio_threshold && got > e.compressed_size.saturating_mul(l.max_ratio) {
                return Err(ContainerError::limit_in(LimitKind::CompressionRatio, part));
            }
            out.extend_from_slice(buf.get(..n).ok_or_else(bad)?);
        }
        if out.len() as u64 != declared {
            return Err(bad());
        }
        // CRC сверяет и `zip`; своя сверка не зависит от его внутренних условий отключения.
        let mut crc = flate2::Crc::new();
        crc.update(&out);
        if crc.sum() != e.crc32 {
            return Err(bad());
        }
        self.total += declared;
        if structured {
            self.structured += declared;
        }
        Ok(out)
    }
}
