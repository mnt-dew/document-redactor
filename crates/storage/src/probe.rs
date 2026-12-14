//! Прототип P-4 (RISK-4): механизмы хранилища на общей папке без файловых блокировок ОС.
//!
//! План этапа 0, S0-32; ТЗ STOR-1, COL-1, COL-2, NFR-3. Одноразовый исследовательский код:
//! до этапа 3 не считается реализацией STOR-1 (план этапа 0, раздел 1).
//!
//! Что здесь проверяется:
//! - блокировка — lock-файл, созданный с `create_new` (`O_EXCL` / `CREATE_NEW`);
//! - heartbeat — счётчик внутри lock-файла, файл обновляется атомарной заменой;
//! - атомарное обновление указателя — временный файл, `fsync`, `rename` с заменой;
//! - неизменяемые объекты, адресуемые SHA-256;
//! - зависшая блокировка (COL-2) определяется наблюдателем по тому, что содержимое lock-файла
//!   не меняется дольше порога **по монотонным часам наблюдателя** ([`StaleDetector`]).
//!   Время из файла и `mtime` не используются: часы компьютеров расходятся, а `mtime` на CIFS
//!   кэшируется.
//!
//! Все файлы с данными — текст `ключ значение` построчно, последняя строка `check <sha256>`
//! от предыдущих строк. Так читатель отличает целый файл от недописанного.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

/// Ошибка прототипа хранилища.
#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    /// Ошибка ввода-вывода.
    #[error("{op} {}: {source}", .path.display())]
    Io {
        /// Операция.
        op: &'static str,
        /// Путь.
        path: PathBuf,
        /// Исходная ошибка.
        #[source]
        source: io::Error,
    },
    /// Файл прочитан, но он недописан или повреждён.
    #[error("повреждённый файл {}: {reason}", .path.display())]
    Corrupt {
        /// Путь.
        path: PathBuf,
        /// Причина.
        reason: String,
    },
    /// Блокировку снял или перехватил другой процесс.
    #[error("блокировка {} потеряна", .path.display())]
    LockLost {
        /// Путь lock-файла.
        path: PathBuf,
    },
    /// Итоговая проверка стресс-теста не пройдена.
    #[error("проверка не пройдена: {0}")]
    Check(String),
}

/// Результат операций прототипа.
pub type Result<T> = std::result::Result<T, ProbeError>;

fn io_err<'a>(op: &'static str, path: &'a Path) -> impl FnOnce(io::Error) -> ProbeError + 'a {
    move |source| ProbeError::Io {
        op,
        path: path.to_path_buf(),
        source,
    }
}

// ---------------------------------------------------------------------------------------------
// Вспомогательное: уникальные имена, повторы, SHA-256.

static COUNTER: AtomicU64 = AtomicU64::new(0);
static RETRIES: AtomicU64 = AtomicU64::new(0);

/// Сколько раз с момента запуска процесса операция была повторена из-за временного отказа
/// (`PermissionDenied`: на Windows — файл в состоянии «удаляется» или занят другим процессом).
#[must_use]
pub fn transient_retries() -> u64 {
    RETRIES.load(Ordering::Relaxed)
}

/// Коды временных отказов, встреченные процессом: «вид/код ОС» → сколько раз (для отчёта
/// S0-33: какие ошибки дают Windows и Linux CIFS).
static RETRY_CODES: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

/// Встреченные временные отказы: `"вид/код ОС" → число`, в порядке ключей.
#[must_use]
pub fn transient_codes() -> Vec<(String, u64)> {
    RETRY_CODES
        .lock()
        .map(|m| m.iter().map(|(k, v)| (k.clone(), *v)).collect())
        .unwrap_or_default()
}

/// Имя компьютера, пригодное для имени файла (только буквы, цифры, `-`, `_`).
fn host_tag() -> &'static str {
    static TAG: OnceLock<String> = OnceLock::new();
    TAG.get_or_init(|| {
        current_host()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .take(32)
            .collect()
    })
}

/// Уникальный суффикс имени: компьютер, процесс, время, счётчик. Компьютер нужен, потому что
/// папка может быть общей для нескольких компьютеров (S0-33).
#[must_use]
pub fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{nanos:x}-{n}", host_tag(), std::process::id())
}

/// Число повторов при временном отказе (с потолком задержки 64 мс — около 1,7 с в сумме).
const MAX_RETRIES: u32 = 30;

/// Временный ли отказ: `PermissionDenied` (Windows: файл удаляется или заменяется другим
/// процессом), `ResourceBusy` (`EBUSY`), `StaleNetworkFileHandle` (`ESTALE`, CIFS),
/// `WouldBlock` (`EAGAIN`).
fn is_transient(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::PermissionDenied
            | io::ErrorKind::ResourceBusy
            | io::ErrorKind::StaleNetworkFileHandle
            | io::ErrorKind::WouldBlock
    )
}

fn note_transient(e: &io::Error) {
    RETRIES.fetch_add(1, Ordering::Relaxed);
    let key = format!(
        "{:?}/{}",
        e.kind(),
        e.raw_os_error().map_or("-".to_owned(), |c| c.to_string())
    );
    if let Ok(mut m) = RETRY_CODES.lock() {
        *m.entry(key).or_insert(0) += 1;
    }
}

/// Повторяет операцию, пока она отказывает временно ([`is_transient`]).
fn retry<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut attempt = 0u32;
    loop {
        match f() {
            Err(e) if is_transient(&e) && attempt < MAX_RETRIES => {
                attempt += 1;
                note_transient(&e);
                thread::sleep(Duration::from_millis(1 << attempt.min(6)));
            }
            r => return r,
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

// ---------------------------------------------------------------------------------------------
// Атомарная запись и чтение.

/// Атомарно заменяет содержимое файла: временный файл рядом, запись, `fsync`, `rename` с
/// заменой, `fsync` каталога (Linux). Читатель видит либо старое, либо новое содержимое целиком.
///
/// # Errors
/// Ошибки ввода-вывода; временный файл при ошибке удаляется.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.tmp-{}", unique_suffix()));
    let written = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(io_err("создание временного файла", &tmp))?;
        f.write_all(bytes).map_err(io_err("запись", &tmp))?;
        f.sync_all().map_err(io_err("fsync", &tmp))?;
        drop(f);
        retry(|| fs::rename(&tmp, path)).map_err(io_err("rename", path))
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written?;
    sync_dir(path);
    Ok(())
}

/// `fsync` каталога, чтобы переименование пережило сбой питания. На Windows каталог так не
/// открыть (нужен `FILE_FLAG_BACKUP_SEMANTICS`), там `MoveFileEx` сам сбрасывает метаданные NTFS.
/// Ошибки не фатальны: на CIFS `fsync` каталога может не поддерживаться.
fn sync_dir(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(d) = fs::File::open(dir)
    {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Читает файл; `None`, если его нет.
///
/// # Errors
/// Ошибки ввода-вывода, кроме «файла нет».
pub fn read_opt(path: &Path) -> Result<Option<Vec<u8>>> {
    match retry(|| fs::read(path)) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_err("чтение", path)(e)),
    }
}

// ---------------------------------------------------------------------------------------------
// Формат записей: `kind`, строки `ключ значение`, `check <sha256>`.

/// Убирает переводы строк из значения (они разделяют поля записи).
fn clean(v: &str) -> String {
    v.replace(['\n', '\r'], " ")
}

fn encode_record(kind: &str, fields: &[(&str, String)]) -> Vec<u8> {
    let mut body = format!("{kind}\n");
    for (k, v) in fields {
        body.push_str(k);
        body.push(' ');
        body.push_str(&clean(v));
        body.push('\n');
    }
    let check = hex(&sha256(body.as_bytes()));
    body.push_str("check ");
    body.push_str(&check);
    body.push('\n');
    body.into_bytes()
}

/// Разбирает запись; `Err(причина)`, если она недописана или повреждена.
fn decode_record(kind: &str, bytes: &[u8]) -> std::result::Result<Vec<(String, String)>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "не UTF-8".to_owned())?;
    let text = text
        .strip_suffix('\n')
        .ok_or_else(|| "нет завершающего перевода строки".to_owned())?;
    let (body, last) = text
        .rsplit_once('\n')
        .ok_or_else(|| "нет строки check".to_owned())?;
    let check = last
        .strip_prefix("check ")
        .ok_or_else(|| "последняя строка не check".to_owned())?;
    let body = &text[..=body.len()];
    if hex(&sha256(body.as_bytes())) != check {
        return Err("контрольная сумма не совпадает".to_owned());
    }
    let mut lines = body.lines();
    if lines.next() != Some(kind) {
        return Err(format!("ожидалась запись {kind}"));
    }
    lines
        .map(|l| {
            l.split_once(' ')
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .ok_or_else(|| format!("строка без значения: {l}"))
        })
        .collect()
}

fn field<'a>(fields: &'a [(String, String)], key: &str) -> std::result::Result<&'a str, String> {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .ok_or_else(|| format!("нет поля {key}"))
}

fn field_u64(fields: &[(String, String)], key: &str) -> std::result::Result<u64, String> {
    field(fields, key)?
        .parse()
        .map_err(|_| format!("поле {key} — не число"))
}

// ---------------------------------------------------------------------------------------------
// Неизменяемые объекты по SHA-256.

/// Идентификатор объекта — SHA-256 его содержимого.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(pub [u8; 32]);

impl ObjectId {
    /// Идентификатор для содержимого.
    #[must_use]
    pub fn of(data: &[u8]) -> Self {
        Self(sha256(data))
    }

    /// Шестнадцатеричная запись.
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }

    /// Разбор шестнадцатеричной записи.
    #[must_use]
    pub fn from_hex(s: &str) -> Option<Self> {
        if s.len() != 64 || !s.is_ascii() {
            return None;
        }
        let mut out = [0u8; 32];
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
        }
        Some(Self(out))
    }
}

/// Хранилище неизменяемых объектов: `<root>/objects/<2 знака>/<62 знака>`.
#[derive(Debug, Clone)]
pub struct ObjectStore {
    root: PathBuf,
}

impl ObjectStore {
    /// Хранилище в каталоге `root`.
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.join("objects"),
        }
    }

    /// Путь объекта.
    #[must_use]
    pub fn path(&self, id: &ObjectId) -> PathBuf {
        let h = id.to_hex();
        self.root.join(&h[..2]).join(&h[2..])
    }

    /// Кладёт объект. Если такой уже есть — ничего не пишет: объект неизменяем, а одинаковое
    /// содержимое даёт одинаковый путь (параллельная запись одного объекта тоже безопасна:
    /// оба `rename` кладут одни и те же байты).
    ///
    /// # Errors
    /// Ошибки ввода-вывода.
    pub fn put(&self, data: &[u8]) -> Result<ObjectId> {
        let id = ObjectId::of(data);
        let path = self.path(&id);
        if path.exists() {
            // Уже лежащая копия сверяется: повреждённую не выдаём за целую.
            self.get(&id)?;
            return Ok(id);
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io_err("создание каталога", dir))?;
        }
        match atomic_write(&path, data) {
            Ok(()) => Ok(id),
            // Параллельно тот же объект положил другой участник, а замену не дал читатель:
            // если на месте целая копия — запись состоялась.
            Err(e) => match self.get(&id) {
                Ok(_) => Ok(id),
                Err(_) => Err(e),
            },
        }
    }

    /// Читает объект и сверяет SHA-256.
    ///
    /// # Errors
    /// Объекта нет, ошибка чтения или содержимое не совпадает с идентификатором.
    pub fn get(&self, id: &ObjectId) -> Result<Vec<u8>> {
        let path = self.path(id);
        let data = retry(|| fs::read(&path)).map_err(io_err("чтение объекта", &path))?;
        if ObjectId::of(&data) != *id {
            return Err(ProbeError::Corrupt {
                path,
                reason: "SHA-256 не совпадает с именем".to_owned(),
            });
        }
        Ok(data)
    }

    /// Все объекты хранилища.
    ///
    /// # Errors
    /// Ошибки чтения каталога или неверные имена файлов.
    pub fn list(&self) -> Result<Vec<ObjectId>> {
        let mut out = Vec::new();
        let dirs = match fs::read_dir(&self.root) {
            Ok(d) => d,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(io_err("чтение каталога", &self.root)(e)),
        };
        for d in dirs {
            let d = d.map_err(io_err("чтение каталога", &self.root))?.path();
            let entries = fs::read_dir(&d).map_err(io_err("чтение каталога", &d))?;
            for e in entries {
                let p = e.map_err(io_err("чтение каталога", &d))?.path();
                let name = format!(
                    "{}{}",
                    d.file_name().unwrap_or_default().to_string_lossy(),
                    p.file_name().unwrap_or_default().to_string_lossy()
                );
                let id = ObjectId::from_hex(&name).ok_or_else(|| ProbeError::Corrupt {
                    path: p.clone(),
                    reason: "посторонний файл в хранилище объектов".to_owned(),
                })?;
                out.push(id);
            }
        }
        out.sort();
        Ok(out)
    }
}

// ---------------------------------------------------------------------------------------------
// Указатель (аналог «текущей редакции»): номер и объект.

/// Указатель: последовательный номер и объект, на который он ссылается.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pointer {
    /// Номер обновления.
    pub seq: u64,
    /// Объект.
    pub object: ObjectId,
}

const POINTER_KIND: &str = "rdk-pointer v1";

impl Pointer {
    /// Байты файла указателя.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        encode_record(
            POINTER_KIND,
            &[
                ("seq", self.seq.to_string()),
                ("object", self.object.to_hex()),
            ],
        )
    }

    /// Разбор файла указателя.
    ///
    /// # Errors
    /// Файл недописан или повреждён.
    pub fn decode(path: &Path, bytes: &[u8]) -> Result<Self> {
        let corrupt = |reason| ProbeError::Corrupt {
            path: path.to_path_buf(),
            reason,
        };
        let f = decode_record(POINTER_KIND, bytes).map_err(corrupt)?;
        let seq = field_u64(&f, "seq").map_err(corrupt)?;
        let object = field(&f, "object")
            .ok()
            .and_then(ObjectId::from_hex)
            .ok_or_else(|| corrupt("неверное поле object".to_owned()))?;
        Ok(Self { seq, object })
    }

    /// Читает указатель; `None`, если файла нет.
    ///
    /// # Errors
    /// Ошибка чтения или повреждённый файл.
    pub fn read(path: &Path) -> Result<Option<Self>> {
        read_opt(path)?.map(|b| Self::decode(path, &b)).transpose()
    }

    /// Атомарно записывает указатель.
    ///
    /// # Errors
    /// Ошибки ввода-вывода.
    pub fn write(&self, path: &Path) -> Result<()> {
        atomic_write(path, &self.encode())
    }
}

// ---------------------------------------------------------------------------------------------
// Блокировка: lock-файл с create_new и heartbeat.

/// Содержимое lock-файла (COL-1: кто, на каком компьютере, с какого времени).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockInfo {
    /// Уникальный признак владельца (по нему владелец узнаёт свой lock-файл).
    pub token: String,
    /// Пользователь.
    pub owner: String,
    /// Компьютер.
    pub host: String,
    /// Время захвата по часам владельца (только для показа; для COL-2 не используется).
    pub since_unix: u64,
    /// Счётчик heartbeat.
    pub counter: u64,
}

const LOCK_KIND: &str = "rdk-lock v1";

impl LockInfo {
    /// Байты lock-файла.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        encode_record(
            LOCK_KIND,
            &[
                ("token", self.token.clone()),
                ("owner", self.owner.clone()),
                ("host", self.host.clone()),
                ("since", self.since_unix.to_string()),
                ("counter", self.counter.to_string()),
            ],
        )
    }

    /// Разбор lock-файла; `None`, если он недописан (владелец ещё пишет) или повреждён.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let f = decode_record(LOCK_KIND, bytes).ok()?;
        Some(Self {
            token: field(&f, "token").ok()?.to_owned(),
            owner: field(&f, "owner").ok()?.to_owned(),
            host: field(&f, "host").ok()?.to_owned(),
            since_unix: field_u64(&f, "since").ok()?,
            counter: field_u64(&f, "counter").ok()?,
        })
    }
}

/// Имя пользователя из окружения.
#[must_use]
pub fn current_user() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "?".to_owned())
}

/// Имя компьютера из окружения или `/etc/hostname`.
#[must_use]
pub fn current_host() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| {
            fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_owned())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "?".to_owned())
}

/// Результат попытки захвата.
#[derive(Debug)]
pub enum Acquire {
    /// Блокировка захвачена.
    Acquired(LockGuard),
    /// Занято. `None` — lock-файл есть, но ещё не дописан или повреждён.
    Busy(Option<LockInfo>),
}

/// Захваченная блокировка. При уничтожении без [`LockGuard::release`] снимается
/// без проверки ошибок.
#[derive(Debug)]
pub struct LockGuard {
    path: PathBuf,
    info: LockInfo,
    released: bool,
}

/// Пытается захватить блокировку `path` (один вызов, без ожидания).
///
/// Lock-файл создаётся с `create_new`: из нескольких процессов создать его сможет только один.
/// Между созданием и записью содержимого другие видят пустой файл — для них это «занято,
/// подробности неизвестны» ([`Acquire::Busy`] с `None`).
///
/// Отказ `create_new` разбирается по тому, что лежит на месте lock-файла:
/// - файл читается — занято;
/// - файл есть, но не открывается (`PermissionDenied` на Windows: прежний lock-файл ещё
///   «удаляется») — занято, подробности неизвестны;
/// - файла нет — его только что сняли (повторить) или в папке нет права создавать файлы;
///   после [`MAX_RETRIES`] попыток — ошибка, а не вечное «занято».
///
/// # Errors
/// Ошибки ввода-вывода, кроме «уже существует».
pub fn try_acquire(path: &Path, owner: &str, host: &str) -> Result<Acquire> {
    let mut attempt = 0u32;
    let mut f = loop {
        match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(f) => break f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists || is_transient(&e) => {
                match fs::read(path) {
                    Ok(b) => return Ok(Acquire::Busy(LockInfo::decode(&b))),
                    Err(r) if is_transient(&r) => return Ok(Acquire::Busy(None)),
                    Err(r) if r.kind() == io::ErrorKind::NotFound => {}
                    Err(r) => return Err(io_err("чтение lock-файла", path)(r)),
                }
                if attempt >= MAX_RETRIES {
                    return Err(io_err("создание lock-файла", path)(e));
                }
                attempt += 1;
                note_transient(&e);
                thread::sleep(Duration::from_millis(1 << attempt.min(6)));
            }
            Err(e) => return Err(io_err("создание lock-файла", path)(e)),
        }
    };
    let info = LockInfo {
        token: format!("{}-{}", clean(host), unique_suffix()),
        owner: owner.to_owned(),
        host: host.to_owned(),
        since_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        counter: 0,
    };
    let filled = f
        .write_all(&info.encode())
        .and_then(|()| f.sync_all())
        .map_err(io_err("запись lock-файла", path));
    drop(f);
    if let Err(e) = filled {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    sync_dir(path);
    Ok(Acquire::Acquired(LockGuard {
        path: path.to_path_buf(),
        info,
        released: false,
    }))
}

impl LockGuard {
    /// Содержимое lock-файла, записанное этим владельцем последним.
    #[must_use]
    pub fn info(&self) -> &LockInfo {
        &self.info
    }

    /// Проверяет, что lock-файл всё ещё наш (вызывать перед фиксацией изменений).
    ///
    /// # Errors
    /// Ошибки чтения.
    pub fn still_ours(&self) -> Result<bool> {
        Ok(read_opt(&self.path)?
            .and_then(|b| LockInfo::decode(&b))
            .is_some_and(|i| i.token == self.info.token))
    }

    /// Heartbeat: увеличивает счётчик и атомарно заменяет lock-файл.
    ///
    /// Между проверкой «файл наш» и заменой есть окно: если именно в этот момент блокировку
    /// сочли зависшей и сняли, замена вернёт её прежнему владельцу. Снимают её только после
    /// 10 минут без heartbeat, так что живой владелец в это окно не попадает (решение — этап 3).
    ///
    /// # Errors
    /// [`ProbeError::LockLost`], если блокировку сняли или перехватили; ошибки ввода-вывода.
    pub fn heartbeat(&mut self) -> Result<u64> {
        if !self.still_ours()? {
            self.released = true;
            return Err(ProbeError::LockLost {
                path: self.path.clone(),
            });
        }
        self.info.counter += 1;
        atomic_write(&self.path, &self.info.encode())?;
        Ok(self.info.counter)
    }

    /// Снимает блокировку, если lock-файл всё ещё наш.
    ///
    /// Файл не удаляется по имени после проверки (между проверкой и удалением его могли бы
    /// снять как зависший и захватить заново — удалили бы чужой), а атомарно переименовывается
    /// в `.released-<суффикс>`; затем сверяется признак владельца. Чужой файл возвращается на
    /// место через `hard_link`, как в [`break_stale`].
    ///
    /// # Errors
    /// [`ProbeError::LockLost`], если её уже сняли; ошибки ввода-вывода.
    pub fn release(mut self) -> Result<()> {
        self.released = true;
        self.take_away("released")
    }

    fn take_away(&self, tag: &str) -> Result<()> {
        let lost = || ProbeError::LockLost {
            path: self.path.clone(),
        };
        let aside = side_name(&self.path, tag);
        match retry(|| fs::rename(&self.path, &aside)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(lost()),
            Err(e) => return Err(io_err("rename lock-файла", &self.path)(e)),
        }
        let ours = fs::read(&aside)
            .ok()
            .and_then(|b| LockInfo::decode(&b))
            .is_some_and(|i| i.token == self.info.token);
        if ours {
            return retry(|| fs::remove_file(&aside)).map_err(io_err("удаление", &aside));
        }
        put_back(&aside, &self.path)?;
        Err(lost())
    }
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        if !self.released {
            let _ = self.take_away("released");
        }
    }
}

/// Имя рядом с `path` для файла, убранного в сторону: `<имя>.<tag>-<суффикс>`.
fn side_name(path: &Path, tag: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{name}.{tag}-{}", unique_suffix()))
}

/// Возвращает убранный в сторону lock-файл на место, не заменяя новую блокировку, если место
/// уже заняли (`hard_link` не перезаписывает). Если вернуть не удалось по другой причине
/// (например, ресурс не поддерживает жёсткие ссылки), файл остаётся под именем `aside` и
/// возвращается ошибка — молча потерять чужую блокировку нельзя.
fn put_back(aside: &Path, path: &Path) -> Result<()> {
    match fs::hard_link(aside, path) {
        Ok(()) => {}
        // Место занял новый владелец: прежний узнает о потере на ближайшем heartbeat.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => {
            return Err(io_err("возврат lock-файла (hard_link)", path)(
                e,
            ));
        }
    }
    retry(|| fs::remove_file(aside)).map_err(io_err("удаление", aside))
}

// ---------------------------------------------------------------------------------------------
// COL-2: зависшая блокировка.

/// Отпечаток состояния lock-файла для наблюдателя: `None` — файла нет, иначе SHA-256 байтов.
/// Каждый heartbeat меняет байты (счётчик), поэтому меняет и отпечаток.
pub type Fingerprint = Option<[u8; 32]>;

/// Отпечаток lock-файла.
///
/// # Errors
/// Ошибки чтения.
pub fn fingerprint(path: &Path) -> Result<Fingerprint> {
    Ok(read_opt(path)?.map(|b| sha256(&b)))
}

/// Состояние блокировки глазами наблюдателя.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Staleness {
    /// Блокировки нет.
    Free,
    /// Блокировка живая (содержимое менялось не дольше порога назад).
    Alive {
        /// Сколько времени содержимое не меняется.
        unchanged_for: Duration,
    },
    /// Блокировка зависла: содержимое не меняется дольше порога.
    Stale {
        /// Сколько времени содержимое не меняется.
        unchanged_for: Duration,
    },
}

/// Наблюдатель за lock-файлом (гипотеза S0-32 для COL-2).
///
/// Отсчёт ведётся от момента, когда **этот** наблюдатель впервые увидел текущее содержимое,
/// по его монотонным часам. Поэтому зависшей блокировку можно счесть не раньше чем через
/// `timeout` после начала наблюдения, даже если владелец умер давно — это осознанная плата
/// за независимость от часов других компьютеров.
#[derive(Debug, Clone)]
pub struct StaleDetector {
    timeout: Duration,
    last: Option<([u8; 32], Instant)>,
}

impl StaleDetector {
    /// Наблюдатель с порогом `timeout` (COL-2: 10 минут).
    #[must_use]
    pub fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            last: None,
        }
    }

    /// Учитывает очередное наблюдение, сделанное в момент `now`.
    pub fn observe(&mut self, fp: Fingerprint, now: Instant) -> Staleness {
        let Some(fp) = fp else {
            self.last = None;
            return Staleness::Free;
        };
        let since = match self.last {
            Some((prev, since)) if prev == fp => since,
            _ => {
                self.last = Some((fp, now));
                now
            }
        };
        let unchanged_for = now.saturating_duration_since(since);
        if unchanged_for >= self.timeout {
            Staleness::Stale { unchanged_for }
        } else {
            Staleness::Alive { unchanged_for }
        }
    }
}

/// Снимает зависшую блокировку, если её содержимое всё ещё совпадает с `observed`.
///
/// Lock-файл атомарно переименовывается в `<имя>.broken-<суффикс>`: из нескольких
/// наблюдателей это удаётся только одному. Если после переименования оказалось, что владелец
/// успел сделать heartbeat (отпечаток другой), файл возвращается на место через `hard_link`
/// (не заменяет новую блокировку, если её уже кто-то захватил). Возвращает `true`, если
/// блокировка снята. Запись в журнал (COL-2) — этап 3.
///
/// Окна, которые этот механизм не закрывает (вход для ADR этапа 3; возникают, только если
/// блокировку уже сочли зависшей, т. е. владелец молчал не меньше порога):
/// - между `rename` и `hard_link` место свободно: если владелец всё-таки ожил, а третий
///   участник успел захватить блокировку, живой владелец её теряет и узнаёт об этом только
///   на ближайшем heartbeat или [`LockGuard::still_ours`] — до того его записи не защищены;
/// - heartbeat владельца, попавший в то же окно, видит «файла нет» и сдаётся
///   ([`ProbeError::LockLost`]), а `hard_link` затем возвращает его файл — получается
///   блокировка без владельца, которая провисит ещё один порог;
/// - то же окно есть в [`LockGuard::release`] прежнего владельца, если его блокировку уже сняли.
///
/// Варианты для этапа 3: номер поколения блокировки (fencing token) в указателе, проверка
/// [`LockGuard::still_ours`] непосредственно перед фиксацией указателя.
///
/// # Errors
/// Ошибки ввода-вывода; если файл не удалось вернуть на место (например, ресурс не
/// поддерживает жёсткие ссылки), он остаётся под именем `.broken-…` и возвращается ошибка.
pub fn break_stale(path: &Path, observed: &[u8; 32]) -> Result<bool> {
    let broken = side_name(path, "broken");
    match retry(|| fs::rename(path, &broken)) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_err("rename lock-файла", path)(e)),
    }
    let same = match retry(|| fs::read(&broken)) {
        Ok(taken) => sha256(&taken) == *observed,
        // Не смогли прочитать — не снимаем вслепую, возвращаем на место.
        Err(e) => {
            put_back(&broken, path)?;
            return Err(io_err("чтение", &broken)(e));
        }
    };
    if same {
        retry(|| fs::remove_file(&broken)).map_err(io_err("удаление", &broken))?;
        return Ok(true);
    }
    // Владелец ожил: вернуть файл, если место ещё свободно.
    put_back(&broken, path)?;
    Ok(false)
}

/// Байты lock-файла, прочитанные один раз: отпечаток и разобранное содержимое (для `watch`:
/// описание относится ровно к той версии, по которой посчитан отпечаток).
///
/// # Errors
/// Ошибки чтения.
pub fn read_lock_state(path: &Path) -> Result<(Fingerprint, Option<LockInfo>)> {
    Ok(match read_opt(path)? {
        None => (None, None),
        Some(b) => (Some(sha256(&b)), LockInfo::decode(&b)),
    })
}

// ---------------------------------------------------------------------------------------------
// Стресс-тест: N участников захватывают блокировку и увеличивают указатель.

/// Имена файлов стресс-теста внутри рабочего каталога.
pub const LOCK_FILE: &str = "lock";
/// Файл указателя.
pub const POINTER_FILE: &str = "pointer";

/// Содержимое объекта для номера `seq`.
#[must_use]
pub fn stress_object(seq: u64) -> Vec<u8> {
    format!("rdk-probe object seq {seq}\n").into_bytes()
}

/// Итог одного участника.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkerReport {
    /// Номера, которые участник записал в указатель.
    pub seqs: Vec<u64>,
    /// Сколько раз блокировка оказалась занята.
    pub busy: u64,
    /// Сколько чтений указателя без блокировки сделано (все — целые файлы).
    pub unlocked_reads: u64,
    /// Повторы из-за временных отказов ([`transient_retries`], на весь процесс; в потоковых
    /// тестах счётчик общий, поэтому сумма по участникам завышена).
    pub retries: u64,
    /// Коды временных отказов ([`transient_codes`]): `вид/код:число` через пробел.
    pub codes: String,
}

impl WorkerReport {
    /// Текст для передачи из дочернего процесса: номера через пробел.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let seqs: Vec<String> = self.seqs.iter().map(u64::to_string).collect();
        encode_record(
            "rdk-probe-worker v1",
            &[
                ("seqs", seqs.join(" ")),
                ("busy", self.busy.to_string()),
                ("reads", self.unlocked_reads.to_string()),
                ("retries", self.retries.to_string()),
                ("codes", self.codes.clone()),
            ],
        )
    }

    /// Разбор [`WorkerReport::encode`].
    ///
    /// # Errors
    /// Файл повреждён.
    pub fn decode(path: &Path, bytes: &[u8]) -> Result<Self> {
        let corrupt = |reason| ProbeError::Corrupt {
            path: path.to_path_buf(),
            reason,
        };
        let f = decode_record("rdk-probe-worker v1", bytes).map_err(corrupt)?;
        let seqs = field(&f, "seqs")
            .map_err(corrupt)?
            .split_whitespace()
            .map(str::parse)
            .collect::<std::result::Result<Vec<u64>, _>>()
            .map_err(|_| corrupt("неверный список seqs".to_owned()))?;
        Ok(Self {
            seqs,
            busy: field_u64(&f, "busy").map_err(corrupt)?,
            unlocked_reads: field_u64(&f, "reads").map_err(corrupt)?,
            retries: field_u64(&f, "retries").map_err(corrupt)?,
            codes: field(&f, "codes").map_err(corrupt)?.to_owned(),
        })
    }
}

/// Сколько ждать блокировку, прежде чем сдаться (защита теста от зависания).
const ACQUIRE_DEADLINE: Duration = Duration::from_secs(120);

/// Маркер «внутри критической секции»: создаётся с `create_new` сразу после захвата
/// блокировки и удаляется перед снятием. Если создать его не удалось, потому что он уже есть,
/// значит внутри одновременно два владельца — прямое нарушение исключительности.
pub const INSIDE_FILE: &str = "inside";

/// Один участник стресс-теста: `iters` раз захватить блокировку в `dir`, создать маркер
/// [`INSIDE_FILE`], прочитать указатель, проверить объект, положить новый объект, убедиться,
/// что lock-файл всё ещё наш, записать указатель с номером на 1 больше, сделать heartbeat,
/// удалить маркер, снять блокировку. Между итерациями — чтение указателя без блокировки
/// (файл всегда должен быть целым).
///
/// # Errors
/// Любая ошибка ввода-вывода, повреждённый файл, потеря блокировки или нарушение инварианта.
pub fn stress_worker(dir: &Path, worker: u32, iters: u32) -> Result<WorkerReport> {
    let lock = dir.join(LOCK_FILE);
    let pointer = dir.join(POINTER_FILE);
    let inside = dir.join(INSIDE_FILE);
    let store = ObjectStore::new(dir);
    let host = current_host();
    let owner = format!("worker-{worker}");
    let mut report = WorkerReport::default();
    for i in 0..iters {
        let started = Instant::now();
        let mut attempt: u64 = 0;
        let mut guard = loop {
            match try_acquire(&lock, &owner, &host)? {
                Acquire::Acquired(g) => break g,
                Acquire::Busy(_) => {
                    report.busy += 1;
                    if started.elapsed() > ACQUIRE_DEADLINE {
                        return Err(ProbeError::Check(format!(
                            "участник {worker}: блокировка не освободилась за {ACQUIRE_DEADLINE:?}"
                        )));
                    }
                    attempt += 1;
                    // Разброс ожидания без генератора случайных чисел.
                    let jitter = (u64::from(worker) * 7919 + attempt * 104_729) % 1500;
                    thread::sleep(Duration::from_micros(200 + jitter));
                }
            }
        };
        match retry(|| {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&inside)
        }) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return Err(ProbeError::Check(format!(
                    "участник {worker}: маркер {INSIDE_FILE} уже есть — два владельца блокировки"
                )));
            }
            Err(e) => return Err(io_err("создание маркера", &inside)(e)),
        }
        let current = Pointer::read(&pointer)?;
        let seq = match current {
            None => 0,
            Some(p) => {
                if store.get(&p.object)? != stress_object(p.seq) {
                    return Err(ProbeError::Check(format!(
                        "указатель {} ссылается на чужой объект",
                        p.seq
                    )));
                }
                p.seq
            }
        };
        let next = seq + 1;
        let object = store.put(&stress_object(next))?;
        if !guard.still_ours()? {
            return Err(ProbeError::Check(format!(
                "участник {worker}: lock-файл перед записью указателя уже не его"
            )));
        }
        Pointer { seq: next, object }.write(&pointer)?;
        guard.heartbeat()?;
        retry(|| fs::remove_file(&inside)).map_err(io_err("удаление маркера", &inside))?;
        guard.release()?;
        report.seqs.push(next);
        if i % 2 == 0 {
            let _ = Pointer::read(&pointer)?;
            report.unlocked_reads += 1;
        }
    }
    report.retries = transient_retries();
    report.codes = transient_codes()
        .iter()
        .map(|(k, v)| format!("{k}:{v}"))
        .collect::<Vec<_>>()
        .join(" ");
    Ok(report)
}

/// Итог проверки стресс-теста.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StressSummary {
    /// Сколько обновлений указателя сделано.
    pub total: u64,
    /// Сколько раз блокировка оказалась занята (сумма по участникам).
    pub busy: u64,
    /// Чтений без блокировки (все — целые файлы).
    pub unlocked_reads: u64,
    /// Повторов из-за временных отказов (сумма по процессам).
    pub retries: u64,
    /// Коды временных отказов по участникам (непустые).
    pub codes: Vec<String>,
}

/// Проверяет итог: нет потерянных обновлений (номера — ровно `1..=N·K` без повторов, значит
/// два владельца блокировки одновременно не писали), указатель указывает на последний номер,
/// все объекты целы, lock-файл снят, временных и «broken» файлов не осталось.
///
/// # Errors
/// [`ProbeError::Check`] с описанием нарушения или ошибки чтения.
pub fn stress_verify(dir: &Path, reports: &[WorkerReport], expected: u64) -> Result<StressSummary> {
    let mut all: Vec<u64> = reports
        .iter()
        .flat_map(|r| r.seqs.iter().copied())
        .collect();
    all.sort_unstable();
    let total = u64::try_from(all.len()).unwrap_or(u64::MAX);
    if total != expected {
        return Err(ProbeError::Check(format!(
            "обновлений {total}, ожидалось {expected}"
        )));
    }
    if let Some(w) = all.windows(2).find(|w| w[0] == w[1]) {
        return Err(ProbeError::Check(format!(
            "номер {} записан дважды — два владельца блокировки одновременно",
            w[0]
        )));
    }
    if all.first() != Some(&1) || all.last() != Some(&expected) {
        return Err(ProbeError::Check(
            "номера не образуют ряд 1..=N·K".to_owned(),
        ));
    }
    let pointer = Pointer::read(&dir.join(POINTER_FILE))?
        .ok_or_else(|| ProbeError::Check("нет файла указателя".to_owned()))?;
    if pointer.seq != expected {
        return Err(ProbeError::Check(format!(
            "указатель {}, ожидалось {expected} — потерянное обновление",
            pointer.seq
        )));
    }
    let store = ObjectStore::new(dir);
    let ids = store.list()?;
    for id in &ids {
        store.get(id)?;
    }
    if u64::try_from(ids.len()).unwrap_or(u64::MAX) != expected {
        return Err(ProbeError::Check(format!(
            "объектов {}, ожидалось {expected}",
            ids.len()
        )));
    }
    if store.get(&pointer.object)? != stress_object(expected) {
        return Err(ProbeError::Check(
            "указатель ссылается не на свой объект".to_owned(),
        ));
    }
    if dir.join(INSIDE_FILE).exists() {
        return Err(ProbeError::Check(
            "маркер критической секции не удалён".to_owned(),
        ));
    }
    if dir.join(LOCK_FILE).exists() {
        return Err(ProbeError::Check("lock-файл не снят".to_owned()));
    }
    let leftovers = leftover_files(dir)?;
    if !leftovers.is_empty() {
        return Err(ProbeError::Check(format!(
            "остались временные файлы: {leftovers:?}"
        )));
    }
    Ok(StressSummary {
        total,
        busy: reports.iter().map(|r| r.busy).sum(),
        unlocked_reads: reports.iter().map(|r| r.unlocked_reads).sum(),
        retries: reports.iter().map(|r| r.retries).sum(),
        codes: reports
            .iter()
            .filter(|r| !r.codes.is_empty())
            .map(|r| r.codes.clone())
            .collect(),
    })
}

/// Временные (`.tmp-`) и снятые (`.broken-`) файлы в каталоге и в хранилище объектов.
fn leftover_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(io_err("чтение каталога", &d))? {
            let p = e.map_err(io_err("чтение каталога", &d))?.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let n = p.file_name().unwrap_or_default().to_string_lossy();
                if n.contains(".tmp-") || n.contains(".broken-") || n.contains(".released-") {
                    out.push(p);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
