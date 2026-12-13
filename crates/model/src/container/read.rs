//! Чтение контейнера с лимитами (ADR-0005 п. 3–5).
//!
//! Бюджет памяти: вход уже в памяти (≤ `max_file_size`, читает `rdk-storage::file::read_limited`),
//! одна читаемая запись — не больше `max_entry_size`; буфер результата растёт по факту
//! распаковки (начальная ёмкость не больше `INITIAL_CAP` независимо от заявленного размера,
//! который недоверен), сумма прочитанного — не больше `max_total`. Сжатые данные читаются
//! прямо из входного среза, без копий.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use flate2::bufread::DeflateDecoder;

use super::error::{ContainerError, Corruption, LimitKind};
use super::limits::{Limits, is_structured};
use super::name::name_key;
use super::scan::{RawEntry, RawMethod, scan};

/// Блок чтения распакованных данных.
const CHUNK: usize = 64 * 1024;
/// Начальная ёмкость буфера записи: заявленный размер недоверен, растём по факту.
const INITIAL_CAP: usize = 1 << 20;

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
    bytes: &'a [u8],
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

/// Метод сжатия в терминах `zip` (для перекрёстной проверки).
fn zip_method(m: RawMethod) -> zip::CompressionMethod {
    match m {
        RawMethod::Stored => zip::CompressionMethod::Stored,
        RawMethod::Deflated => zip::CompressionMethod::Deflated,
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
                || z.crc32() != e.crc32
                || z.compression() != zip_method(e.method)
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
            bytes,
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
    /// Учёт в `max_structured_total` — только по расширению имени (`.xml`, `.rels`, `.json`;
    /// дополнительная консервативная проверка). **Всё, что отдаётся разборщику XML/JSON, нужно
    /// читать через [`SafeZip::read_structured`]**: имя части приходит от автора файла и не
    /// может определять, считается ли она в бюджет разборщика.
    ///
    /// # Errors
    /// `Corrupted(MissingPart)` — записи нет; `LimitsExceeded` — превышен лимит записи, суммы
    /// или коэффициента сжатия; `Corrupted(BadData)` — поток повреждён, размер или CRC не
    /// совпадают с заявленными, после конца потока остались лишние байты.
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, ContainerError> {
        let i = self.index_of(name)?;
        self.read_index(i, false)
    }

    /// Распаковывает запись, которая пойдёт в разборщик XML/JSON (`io_docx`, `.rdk`): запись
    /// всегда учитывается в `max_structured_total`, какое бы расширение ни было у имени.
    /// Остальное — как в [`SafeZip::read`].
    ///
    /// # Errors
    /// Как у [`SafeZip::read`]; сверх того `LimitsExceeded(StructuredTotal)`.
    pub fn read_structured(&mut self, name: &str) -> Result<Vec<u8>, ContainerError> {
        let i = self.index_of(name)?;
        self.read_index(i, true)
    }

    fn index_of(&self, name: &str) -> Result<usize, ContainerError> {
        self.by_key
            .get(&name_key(name))
            .copied()
            .ok_or_else(|| ContainerError::corrupted_in(Corruption::MissingPart, name))
    }

    fn read_index(&mut self, i: usize, force_structured: bool) -> Result<Vec<u8>, ContainerError> {
        let e = self
            .entries
            .get(i)
            .ok_or_else(|| ContainerError::corrupted(Corruption::BadCentralDirectory))?;
        let part = e.name.as_str();
        let bad = || ContainerError::corrupted_in(Corruption::BadData, part);
        let structured = force_structured || is_structured(part);
        let l = &self.limits;
        let declared = e.uncompressed_size;
        // Заявленный размер недоверен: буфер растёт по факту распаковки.
        let cap = usize::try_from(declared.min(l.max_entry_size))
            .map_err(|_| bad())?
            .min(INITIAL_CAP);
        let mut out = Vec::with_capacity(cap);

        // Сжатые данные — срез, размеченный сканером (лежит внутри входа, не перекрывается с
        // другими записями).
        let start = usize::try_from(e.data_offset).map_err(|_| bad())?;
        let len = usize::try_from(e.compressed_size).map_err(|_| bad())?;
        let end = start.checked_add(len).ok_or_else(bad)?;
        let data = self.bytes.get(start..end).ok_or_else(bad)?;
        let mut src = match e.method {
            RawMethod::Stored => Source::Stored(data),
            // Пустой deflate-поток (`compressed_size == 0`) — незавершённый: отвергается как
            // BadData. Осознанная строгость: писатели кладут минимум 2 байта (`03 00`).
            RawMethod::Deflated => Source::Deflated(DeflateDecoder::new(data)),
        };

        let mut crc = flate2::Crc::new();
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = src.read(&mut buf).map_err(|_| bad())?;
            if n == 0 {
                break;
            }
            let chunk = buf.get(..n).ok_or_else(bad)?;
            let got = (out.len() + n) as u64;
            // Фактически распаковано больше заявленного — заголовок лжёт; дальше не читаем.
            if got > declared {
                return Err(bad());
            }
            // Дополнительная защита: недостижимо, пока `scan` отвергает заявленное сверх
            // `max_entry_size`, а `got <= declared` проверено выше.
            if got > l.max_entry_size {
                return Err(ContainerError::limit_in(LimitKind::EntrySize, part));
            }
            // Достижимо при повторном чтении записей: `total` накапливается между вызовами.
            if self.total.saturating_add(got) > l.max_total {
                return Err(ContainerError::limit_in(LimitKind::Total, part));
            }
            if structured && self.structured.saturating_add(got) > l.max_structured_total {
                return Err(ContainerError::limit_in(LimitKind::StructuredTotal, part));
            }
            // Дополнительная защита: недостижимо, пока `scan` проверяет коэффициент по
            // заявленному размеру, а `got <= declared`.
            if got > l.ratio_threshold && got > e.compressed_size.saturating_mul(l.max_ratio) {
                return Err(ContainerError::limit_in(LimitKind::CompressionRatio, part));
            }
            crc.update(chunk);
            out.extend_from_slice(chunk);
        }
        if out.len() as u64 != declared {
            return Err(bad());
        }
        // Поток deflate кончился, а сжатых байт осталось: мусор за концом потока (данные,
        // которые другой читатель мог бы истолковать иначе).
        if src.unread() != 0 {
            return Err(bad());
        }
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

/// Источник распакованных байт записи над срезом сжатых данных.
enum Source<'d> {
    Stored(&'d [u8]),
    Deflated(DeflateDecoder<&'d [u8]>),
}

impl Source<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Stored(s) => Read::read(s, buf),
            Self::Deflated(d) => d.read(buf),
        }
    }

    /// Сколько сжатых байт не потреблено (после конца данных должно быть 0).
    fn unread(&self) -> usize {
        match self {
            Self::Stored(s) => s.len(),
            Self::Deflated(d) => d.get_ref().len(),
        }
    }
}
